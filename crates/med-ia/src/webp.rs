//! WebP: lossy re-encode by quality search. Lossless and animated WebP are
//! returned unchanged.

use crate::decode::decode;
use crate::options::Options;
use crate::raster::Raster;
use crate::search::{lowest_passing, Candidate};
use crate::ssim::ssim;

/// What kind of WebP file this is, from its RIFF chunks.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Lossy,
    Lossless,
    Animated,
}

pub(crate) fn kind(data: &[u8]) -> (Kind, bool) {
    let mut kind = Kind::Lossy;
    let mut icc = false;
    let mut i = 12;
    while i + 8 <= data.len() {
        let tag = &data[i..i + 4];
        let len = u32::from_le_bytes([data[i + 4], data[i + 5], data[i + 6], data[i + 7]]) as usize;
        match tag {
            b"VP8X" if data.get(i + 8).is_some_and(|f| f & 0x02 != 0) => {
                return (Kind::Animated, false)
            }
            b"ANIM" | b"ANMF" => return (Kind::Animated, false),
            b"VP8L" => kind = Kind::Lossless,
            b"ICCP" => icc = true,
            _ => {}
        }
        i += 8 + len + (len & 1);
    }
    (kind, icc)
}

pub(crate) fn optimize(input: &[u8], reference: &Raster, opts: &Options) -> Option<(Vec<u8>, f64)> {
    let (k, _) = kind(input);
    let icc_blocks =
        !opts.strip_metadata && crate::icc::would_shift_colours(input, crate::format::Format::Webp);
    if k != Kind::Lossy || opts.lossless_only || icc_blocks {
        return None;
    }
    let qualities: Vec<u8> = (30..=95).collect();
    let c = lowest_passing(&qualities, opts.level.target_ssim(), |q| {
        let enc = webp::Encoder::from_rgba(&reference.rgba, reference.w, reference.h);
        let bytes = enc.encode(f32::from(q)).to_vec();
        let (decoded, _) = decode(&bytes).ok()?;
        Some(Candidate {
            ssim: ssim(reference, &decoded),
            bytes,
        })
    })?;
    Some((c.bytes, c.ssim))
}

/// libwebp cannot encode a side longer than this.
const MAX_SIDE: u32 = 16383;

/// Encode from pixels: a lossless candidate, plus a lossy one found by search
/// unless `lossless_only`. The smaller one wins.
pub(crate) fn encode_raster(reference: &Raster, opts: &Options) -> Option<Candidate> {
    if reference.w > MAX_SIDE || reference.h > MAX_SIDE {
        return None;
    }
    let enc = webp::Encoder::from_rgba(&reference.rgba, reference.w, reference.h);
    let mut best = Candidate {
        bytes: enc.encode_lossless().to_vec(),
        ssim: 1.0,
    };
    if !opts.lossless_only {
        let qualities: Vec<u8> = (30..=95).collect();
        let lossy = lowest_passing(&qualities, opts.level.target_ssim(), |q| {
            let bytes = enc.encode(f32::from(q)).to_vec();
            let (decoded, _) = decode(&bytes).ok()?;
            Some(Candidate {
                ssim: ssim(reference, &decoded),
                bytes,
            })
        });
        if let Some(c) = lossy {
            if c.bytes.len() < best.bytes.len() {
                best = c;
            }
        }
    }
    Some(best)
}
