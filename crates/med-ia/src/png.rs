//! PNG: lossless `oxipng`, plus a palette candidate found by search.

use color_quant::NeuQuant;

use crate::decode::decode;
use crate::error::Result;
use crate::options::Options;
use crate::raster::Raster;
use crate::search::{lowest_passing, Candidate};
use crate::ssim::ssim;

pub(crate) struct Png {
    pub bytes: Vec<u8>,
    pub ssim: f64,
}

/// Chunk types present in a PNG, in order.
fn chunk_types(data: &[u8]) -> Vec<[u8; 4]> {
    let mut v = Vec::new();
    let mut i = 8;
    while i + 12 <= data.len() {
        let len = u32::from_be_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]) as usize;
        v.push([data[i + 4], data[i + 5], data[i + 6], data[i + 7]]);
        i += 12 + len;
    }
    v
}

/// APNG files are not touched: the tools involved only keep the first frame.
pub(crate) fn is_animated(data: &[u8]) -> bool {
    chunk_types(data).iter().any(|c| c == b"acTL")
}

fn oxipng_opts(opts: &Options) -> oxipng::Options {
    let mut o = oxipng::Options::from_preset(2);
    o.strip = if opts.strip_metadata {
        oxipng::StripChunks::Safe
    } else {
        oxipng::StripChunks::None
    };
    o
}

fn lossless(input: &[u8], reference: &Raster, opts: &Options) -> Option<Vec<u8>> {
    let out = oxipng::optimize_from_memory(input, &oxipng_opts(opts)).ok()?;
    let (decoded, _) = decode(&out).ok()?;
    (decoded.rgba == reference.rgba).then_some(out)
}

fn palette_candidate(reference: &Raster, colors: usize, opts: &Options) -> Option<Candidate> {
    let pixels = (reference.w as usize) * (reference.h as usize);
    let samplefac = (pixels / 200_000).clamp(1, 10) as i32;
    let nq = NeuQuant::new(samplefac, colors, &reference.rgba);
    let map = nq.color_map_rgba();
    let mut indices = Vec::with_capacity(pixels);
    let mut recon = Vec::with_capacity(pixels * 4);
    for px in reference.rgba.chunks_exact(4) {
        let idx = nq.index_of(px);
        indices.push(idx as u8);
        recon.extend_from_slice(&map[idx * 4..idx * 4 + 4]);
    }
    let approx = Raster {
        w: reference.w,
        h: reference.h,
        rgba: recon,
    };
    // A palette can band a smooth gradient into another hue while the mean
    // score stays high, so colour is checked block by block as well.
    if crate::ssim::chroma_block_max(reference, &approx) > opts.level.max_palette_chroma_error() {
        return None;
    }
    let score = ssim(reference, &approx);

    let mut encoded = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut encoded, reference.w, reference.h);
        enc.set_color(png::ColorType::Indexed);
        enc.set_depth(png::BitDepth::Eight);
        let n = map.len() / 4;
        enc.set_palette(
            map.chunks_exact(4)
                .flat_map(|c| [c[0], c[1], c[2]])
                .collect::<Vec<u8>>(),
        );
        if map.chunks_exact(4).any(|c| c[3] != 255) {
            enc.set_trns(
                map.chunks_exact(4)
                    .take(n)
                    .map(|c| c[3])
                    .collect::<Vec<u8>>(),
            );
        }
        let mut w = enc.write_header().ok()?;
        w.write_image_data(&indices).ok()?;
    }
    let bytes = oxipng::optimize_from_memory(&encoded, &oxipng_opts(opts)).ok()?;
    Some(Candidate { bytes, ssim: score })
}

fn palette_search(reference: &Raster, opts: &Options) -> Option<Candidate> {
    const COLORS: [usize; 13] = [4, 6, 8, 12, 16, 24, 32, 48, 64, 96, 128, 192, 256];
    lowest_passing(&COLORS, opts.level.target_ssim(), |n| {
        palette_candidate(reference, n, opts)
    })
}

/// Pixels to PNG without changing them: RGB when opaque, RGBA otherwise.
fn plain_png(reference: &Raster, opts: &Options) -> Option<Vec<u8>> {
    let alpha = reference.has_alpha();
    let data: Vec<u8> = if alpha {
        reference.rgba.clone()
    } else {
        reference
            .rgba
            .chunks_exact(4)
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect()
    };
    let mut encoded = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut encoded, reference.w, reference.h);
        enc.set_color(if alpha {
            png::ColorType::Rgba
        } else {
            png::ColorType::Rgb
        });
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().ok()?;
        w.write_image_data(&data).ok()?;
    }
    oxipng::optimize_from_memory(&encoded, &oxipng_opts(opts)).ok()
}

/// Encode from pixels: a lossless candidate, plus a palette candidate unless
/// `lossless_only`. The smaller one wins.
pub(crate) fn encode_raster(reference: &Raster, opts: &Options) -> Option<Candidate> {
    let mut best = plain_png(reference, opts).map(|bytes| Candidate { bytes, ssim: 1.0 });
    if !opts.lossless_only {
        if let Some(c) = palette_search(reference, opts) {
            if best.as_ref().is_none_or(|b| c.bytes.len() < b.bytes.len()) {
                best = Some(c);
            }
        }
    }
    best
}

/// `None` means no candidate was produced; the caller keeps the input.
pub(crate) fn optimize(input: &[u8], reference: &Raster, opts: &Options) -> Result<Option<Png>> {
    let mut best = lossless(input, reference, opts).map(|bytes| Png { bytes, ssim: 1.0 });

    let icc_blocks =
        !opts.strip_metadata && crate::icc::would_shift_colours(input, crate::format::Format::Png);
    if !opts.lossless_only && !icc_blocks {
        if let Some(c) = palette_search(reference, opts) {
            if best.as_ref().is_none_or(|b| c.bytes.len() < b.bytes.len()) {
                best = Some(Png {
                    bytes: c.bytes,
                    ssim: c.ssim,
                });
            }
        }
    }
    Ok(best)
}
