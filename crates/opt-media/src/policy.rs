use crate::decode::decode;
use crate::error::{Error, Result};
use crate::format::Format;
use crate::options::{Options, Output};
use crate::{gif, jpeg, png, webp};

/// Optimise one image. The output has the same format as the input.
///
/// Unless [`Options::keep_if_larger`] is false, the returned bytes are never
/// longer than `input`: when nothing smaller was found the input is returned
/// and `changed` is false.
pub fn optimize(input: &[u8], opts: &Options) -> Result<Output> {
    let format = Format::detect(input).ok_or(Error::UnsupportedFormat)?;
    let (reference, orientation) = decode(input)?;
    let (width, height) = (reference.w, reference.h);

    let candidate: Option<(Vec<u8>, f64)> = match format {
        Format::Jpeg => {
            jpeg::optimize(input, &reference, orientation, opts)?.map(|r| (r.bytes, r.ssim))
        }
        Format::Png if png::is_animated(input) => None,
        Format::Png => png::optimize(input, &reference, opts)?.map(|r| (r.bytes, r.ssim)),
        Format::Gif => gif::optimize(input, opts)?.map(|g| (g.bytes, g.ssim)),
        Format::Webp => webp::optimize(input, &reference, opts),
    };

    match candidate {
        Some((bytes, ssim)) if !opts.keep_if_larger || bytes.len() < input.len() => Ok(Output {
            bytes,
            format,
            width,
            height,
            changed: true,
            ssim,
        }),
        _ => Ok(Output {
            bytes: input.to_vec(),
            format,
            width,
            height,
            changed: false,
            ssim: 1.0,
        }),
    }
}

/// Quality score (SSIM, 0..=1) of `candidate` against `reference`. Both are
/// decoded first, with EXIF orientation applied. Dimension mismatch scores 0.
pub fn compare(reference: &[u8], candidate: &[u8]) -> Result<f64> {
    let (a, _) = decode(reference)?;
    let (b, _) = decode(candidate)?;
    Ok(crate::ssim::ssim(&a, &b))
}
