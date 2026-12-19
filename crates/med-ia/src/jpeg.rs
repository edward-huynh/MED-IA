//! JPEG: lossless Huffman optimisation, plus lossy re-encode found by search.

use turbojpeg::{Compressor, Image, PixelFormat, Subsamp, Transform, TransformOp, Transformer};

use crate::decode::decode;
use crate::error::{Error, Result};
use crate::level::Level;
use crate::options::Options;
use crate::raster::Raster;
use crate::search::{lowest_passing, lowest_passing_or_max, Candidate};
use crate::ssim::ssim;

pub(crate) struct Jpeg {
    pub bytes: Vec<u8>,
    pub ssim: f64,
}

/// True when an APP2 ICC_PROFILE segment is present.
pub(crate) fn has_icc(data: &[u8]) -> bool {
    let mut i = 2;
    while i + 4 <= data.len() && data[i] == 0xFF {
        let marker = data[i + 1];
        if marker == 0xDA || marker == 0xD9 {
            break;
        }
        let len = usize::from(u16::from_be_bytes([data[i + 2], data[i + 3]]));
        if marker == 0xE2 && data[i + 4..].starts_with(b"ICC_PROFILE\0") {
            return true;
        }
        i += 2 + len;
    }
    false
}

fn transform_op(orientation: u8) -> Option<TransformOp> {
    match orientation {
        2 => Some(TransformOp::Hflip),
        3 => Some(TransformOp::Rot180),
        4 => Some(TransformOp::Vflip),
        5 => Some(TransformOp::Transpose),
        6 => Some(TransformOp::Rot90),
        7 => Some(TransformOp::Transverse),
        8 => Some(TransformOp::Rot270),
        _ => None,
    }
}

/// Lossless candidate: optimised Huffman tables. Verified against the
/// reference before it is returned. Without rotation the decoded pixels are
/// identical. Rotating baked into the pixels moves DCT blocks, which can
/// differ from rotating decoded pixels by IDCT rounding, so that case is
/// accepted at SSIM >= 0.9995 and the score is reported.
fn lossless(input: &[u8], reference: &Raster, orientation: u8, opts: &Options) -> Option<Jpeg> {
    let mut t = Transform::default();
    t.optimize = true;
    if opts.strip_metadata {
        t.copy_none = true;
        if orientation != 1 {
            // The pixels must carry the rotation once EXIF is gone.
            t.op = transform_op(orientation)?;
            t.perfect = true;
        }
    }
    let mut transformer = Transformer::new().ok()?;
    let out = transformer.transform_to_vec(&t, input).ok()?;
    let (decoded, _) = decode(&out).ok()?;
    if decoded.rgba == reference.rgba {
        return Some(Jpeg {
            bytes: out,
            ssim: 1.0,
        });
    }
    let rotated = opts.strip_metadata && orientation != 1;
    let score = ssim(reference, &decoded);
    (rotated && score >= 0.9995).then_some(Jpeg {
        bytes: out,
        ssim: score,
    })
}

fn encode_lossy(reference: &Raster, quality: u8, subsamp: Subsamp) -> Option<Candidate> {
    let mut comp = Compressor::new().ok()?;
    comp.set_quality(i32::from(quality)).ok()?;
    comp.set_subsamp(subsamp).ok()?;
    comp.set_optimize(true).ok()?;
    let img = Image {
        pixels: reference.rgba.as_slice(),
        width: reference.w as usize,
        pitch: reference.w as usize * 4,
        height: reference.h as usize,
        format: PixelFormat::RGBA,
    };
    let bytes = comp.compress_to_vec(img).ok()?;
    let (decoded, _) = decode(&bytes).ok()?;
    let score = ssim(reference, &decoded);
    Some(Candidate { bytes, ssim: score })
}

/// `None` means no candidate was produced; the caller keeps the input.
pub(crate) fn optimize(
    input: &[u8],
    reference: &Raster,
    orientation: u8,
    opts: &Options,
) -> Result<Option<Jpeg>> {
    let mut best: Option<Jpeg> = lossless(input, reference, orientation, opts);

    let header = turbojpeg::read_header(input).map_err(|e| Error::Decode(e.to_string()))?;
    let icc_blocks_lossy = has_icc(input) && !opts.strip_metadata;
    if !opts.lossless_only && !icc_blocks_lossy && !reference.has_alpha() {
        let subsamp = if header.subsamp == Subsamp::Gray {
            Subsamp::Gray
        } else if opts.level <= Level::new(15).expect("valid") {
            Subsamp::None
        } else {
            Subsamp::Sub2x2
        };
        let qualities: Vec<u8> = (30..=95).collect();
        let target = opts.level.target_ssim();
        if let Some(c) = lowest_passing(&qualities, target, |q| encode_lossy(reference, q, subsamp))
        {
            if best.as_ref().is_none_or(|b| c.bytes.len() < b.bytes.len()) {
                best = Some(Jpeg {
                    bytes: c.bytes,
                    ssim: c.ssim,
                });
            }
        }
    }
    Ok(best)
}

/// Lossy encode from opaque pixels. When no quality reaches the target the
/// best one is used anyway, so a result is always produced.
pub(crate) fn encode_raster(reference: &Raster, opts: &Options) -> Option<Candidate> {
    let subsamp = if opts.level <= Level::new(15).expect("valid") {
        Subsamp::None
    } else {
        Subsamp::Sub2x2
    };
    let qualities: Vec<u8> = (30..=95).collect();
    lowest_passing_or_max(&qualities, opts.level.target_ssim(), |q| {
        encode_lossy(reference, q, subsamp)
    })
}
