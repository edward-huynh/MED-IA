use std::io::Cursor;

use crate::decode::decode;
use crate::error::{Error, Result};
use crate::format::Format;
use crate::options::{Options, Output, Target};
use crate::raster::Raster;
use crate::ssim::QualityStats;
use crate::{gif, icc, jpeg, png, resize, webp};

/// Optimise one image.
///
/// By default the format and size are kept and the returned bytes are never
/// longer than `input` (unless [`Options::keep_if_larger`] is false): when
/// nothing smaller was found the input is returned and `changed` is false.
///
/// [`Options::target`] and [`Options::max_size`] change that contract. When a
/// format or a size is requested explicitly, the result has that format and
/// size even if it is larger than the input, and `larger_than_input` says so.
/// [`Target::Smallest`] picks the smallest of the candidate formats, the input
/// included.
pub fn optimize(input: &[u8], opts: &Options) -> Result<Output> {
    let in_fmt = Format::detect(input).ok_or(Error::UnsupportedFormat)?;
    check_pixel_limit(input, opts)?;
    let (reference, orientation) = decode(input)?;

    let resize_to = opts
        .max_size
        .and_then(|s| resize::fit(reference.w, reference.h, s));
    let explicit = match opts.target {
        Target::Format(f) => Some(f),
        _ => None,
    };
    let converting = explicit.is_some_and(|f| f != in_fmt);
    let smallest = opts.target == Target::Smallest;

    if opts.lossless_only {
        if resize_to.is_some() {
            return Err(Error::Unsupported(
                "lossless_only cannot be combined with a size".into(),
            ));
        }
        if let Some(f @ (Format::Jpeg | Format::Gif)) = explicit.filter(|f| *f != in_fmt) {
            return Err(Error::Unsupported(format!(
                "lossless_only cannot convert to {}",
                f.extension()
            )));
        }
    }

    let reencoding = resize_to.is_some() || converting;
    if !reencoding && !smallest {
        return keep_format(input, in_fmt, &reference, orientation, opts);
    }

    let animated = is_animated(input, in_fmt)?;
    if animated {
        if converting {
            return Err(Error::Unsupported(
                "an animated image cannot be converted to another format".into(),
            ));
        }
        match (resize_to, in_fmt) {
            (None, _) => return keep_format(input, in_fmt, &reference, orientation, opts),
            (Some(to), Format::Gif) => {
                let g = gif::optimize(input, opts, Some(to))?
                    .ok_or_else(|| Error::Encode("GIF resize produced no result".into()))?;
                return Ok(output(input, Format::Gif, to.0, to.1, g.bytes, g.ssim));
            }
            (Some(_), _) => {
                return Err(Error::Unsupported(
                    "an animated PNG or WebP cannot be resized".into(),
                ))
            }
        }
    }

    // A re-encode drops the colour profile. That is harmless for sRGB and
    // visible otherwise, so it needs the caller's consent.
    let profile_would_be_lost =
        !opts.strip_metadata && icc::extract(input, in_fmt).is_some_and(|p| !icc::is_srgb(&p));
    if profile_would_be_lost && reencoding {
        return Err(Error::ColorProfile);
    }

    let resized;
    let work: &Raster = match resize_to {
        Some((nw, nh)) => {
            resized = resize::resize_raster(&reference, nw, nh);
            &resized
        }
        None => &reference,
    };

    if !smallest {
        let fmt = explicit.unwrap_or(in_fmt);
        let (bytes, ssim) = reencode(fmt, work, opts)?
            .ok_or_else(|| Error::Encode(format!("could not encode {}", fmt.extension())))?;
        return Ok(output(input, fmt, work.w, work.h, bytes, ssim));
    }

    // Smallest: every sensible candidate, the input format's own optimiser
    // included when the size is unchanged.
    let mut candidates: Vec<(Format, Vec<u8>, f64)> = Vec::new();
    if resize_to.is_none() {
        if let Some((b, s)) = same_format(input, in_fmt, &reference, orientation, opts)? {
            candidates.push((in_fmt, b, s));
        }
    }
    if !profile_would_be_lost {
        let mut formats = vec![Format::Webp, Format::Png];
        if !work.has_alpha() {
            formats.push(Format::Jpeg);
        }
        if in_fmt == Format::Gif {
            formats.push(Format::Gif);
        }
        for f in formats {
            let covered = f == in_fmt && resize_to.is_none();
            // A PNG of a lossy source is never competitive and costs seconds.
            let pointless = f == Format::Png && in_fmt == Format::Jpeg;
            if covered
                || pointless
                || (opts.lossless_only && matches!(f, Format::Jpeg | Format::Gif))
            {
                continue;
            }
            if let Some((b, s)) = reencode(f, work, opts)? {
                candidates.push((f, b, s));
            }
        }
    }
    let best = candidates.into_iter().min_by_key(|c| c.1.len());
    match best {
        Some((f, b, s)) if resize_to.is_some() || !opts.keep_if_larger || b.len() < input.len() => {
            Ok(output(input, f, work.w, work.h, b, s))
        }
        _ => Ok(unchanged(input, in_fmt, &reference)),
    }
}

fn output(
    input: &[u8],
    format: Format,
    width: u32,
    height: u32,
    bytes: Vec<u8>,
    ssim: f64,
) -> Output {
    Output {
        larger_than_input: bytes.len() >= input.len(),
        bytes,
        format,
        width,
        height,
        changed: true,
        ssim,
    }
}

fn unchanged(input: &[u8], format: Format, reference: &Raster) -> Output {
    Output {
        bytes: input.to_vec(),
        format,
        width: reference.w,
        height: reference.h,
        changed: false,
        ssim: 1.0,
        larger_than_input: false,
    }
}

/// The classic contract: same format, same size, never larger.
fn keep_format(
    input: &[u8],
    format: Format,
    reference: &Raster,
    orientation: u8,
    opts: &Options,
) -> Result<Output> {
    match same_format(input, format, reference, orientation, opts)? {
        Some((bytes, ssim)) if !opts.keep_if_larger || bytes.len() < input.len() => Ok(Output {
            bytes,
            format,
            width: reference.w,
            height: reference.h,
            changed: true,
            ssim,
            larger_than_input: false,
        }),
        _ => Ok(unchanged(input, format, reference)),
    }
}

/// Optimise in the input's own format, starting from the input bytes so that
/// lossless transforms are possible.
fn same_format(
    input: &[u8],
    format: Format,
    reference: &Raster,
    orientation: u8,
    opts: &Options,
) -> Result<Option<(Vec<u8>, f64)>> {
    Ok(match format {
        Format::Jpeg => {
            jpeg::optimize(input, reference, orientation, opts)?.map(|r| (r.bytes, r.ssim))
        }
        Format::Png if png::is_animated(input) => None,
        Format::Png => png::optimize(input, reference, opts)?.map(|r| (r.bytes, r.ssim)),
        Format::Gif => gif::optimize(input, opts, None)?.map(|g| (g.bytes, g.ssim)),
        Format::Webp => webp::optimize(input, reference, opts),
    })
}

/// Encode pixels in `format`. Quality is searched against the pixels given.
fn reencode(format: Format, work: &Raster, opts: &Options) -> Result<Option<(Vec<u8>, f64)>> {
    Ok(match format {
        Format::Jpeg => {
            if work.w > 65_535 || work.h > 65_535 {
                None
            } else {
                let flat = work.flatten(opts.background);
                jpeg::encode_raster(&flat, opts).map(|c| (c.bytes, c.ssim))
            }
        }
        Format::Png => png::encode_raster(work, opts).map(|c| (c.bytes, c.ssim)),
        Format::Webp => webp::encode_raster(work, opts).map(|c| (c.bytes, c.ssim)),
        Format::Gif => gif::from_raster(work, opts)?.map(|g| (g.bytes, g.ssim)),
    })
}

fn is_animated(input: &[u8], format: Format) -> Result<bool> {
    Ok(match format {
        Format::Jpeg => false,
        Format::Png => png::is_animated(input),
        Format::Webp => webp::kind(input).0 == webp::Kind::Animated,
        Format::Gif => gif::frame_count(input)? > 1,
    })
}

fn check_pixel_limit(input: &[u8], opts: &Options) -> Result<()> {
    let Some(limit) = opts.max_input_pixels else {
        return Ok(());
    };
    let (w, h) = dimensions(input)?;
    let pixels = u64::from(w) * u64::from(h);
    if pixels > limit {
        return Err(Error::TooLarge { pixels, limit });
    }
    Ok(())
}

/// Like [`compare`], with statistics over 64x64 blocks that show local damage
/// a whole-image mean can hide. Experimental: `optimize` still targets the mean.
pub fn compare_detailed(reference: &[u8], candidate: &[u8]) -> Result<QualityStats> {
    let (a, _) = decode(reference)?;
    let (b, _) = decode(candidate)?;
    Ok(crate::ssim::ssim_stats(&a, &b))
}

/// Width and height of an image without decoding it, from its header. EXIF
/// orientation is not applied. Useful to budget memory before calling
/// [`optimize`], which needs roughly 18 bytes per pixel while it runs.
pub fn dimensions(input: &[u8]) -> Result<(u32, u32)> {
    image::ImageReader::new(Cursor::new(input))
        .with_guessed_format()
        .map_err(|e| Error::Decode(e.to_string()))?
        .into_dimensions()
        .map_err(|e| Error::Decode(e.to_string()))
}

/// Quality score (SSIM, 0..=1) of `candidate` against `reference`. Both are
/// decoded first, with EXIF orientation applied. Dimension mismatch scores 0.
pub fn compare(reference: &[u8], candidate: &[u8]) -> Result<f64> {
    let (a, _) = decode(reference)?;
    let (b, _) = decode(candidate)?;
    Ok(crate::ssim::ssim(&a, &b))
}
