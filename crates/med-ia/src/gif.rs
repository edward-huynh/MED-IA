//! GIF (static and animated): composite frames, merge near-identical frames,
//! quantise to one global palette by search, re-encode as changed rectangles.

use std::borrow::Cow;
use std::collections::HashMap;
use std::io::Cursor;

use color_quant::NeuQuant;
use gif::{ColorOutput, DecodeOptions, DisposalMethod, Encoder, Frame, Repeat};

use crate::error::{Error, Result};
use crate::options::Options;
use crate::raster::Raster;
use crate::search::{lowest_passing, lowest_passing_or_max, Candidate};
use crate::ssim::ssim;

/// Below this level frames are never merged.
const MERGE_FROM_LEVEL: u8 = 40;

struct Anim {
    w: u16,
    h: u16,
    /// `None` for a single frame: no loop extension is written.
    repeat: Option<Repeat>,
    /// Full-canvas RGBA (alpha is 0 or 255) and delay in centiseconds.
    frames: Vec<(Raster, u16)>,
}

fn err(e: impl std::fmt::Display) -> Error {
    Error::Decode(e.to_string())
}

fn decode_frames(input: &[u8], max_pixels: Option<u64>) -> Result<Anim> {
    let mut o = DecodeOptions::new();
    o.set_color_output(ColorOutput::RGBA);
    let mut dec = o.read_info(Cursor::new(input)).map_err(err)?;
    let (w, h) = (dec.width(), dec.height());
    let repeat = dec.repeat();
    let frame_pixels = u64::from(w) * u64::from(h);
    let mut canvas = vec![0u8; usize::from(w) * usize::from(h) * 4];
    let mut frames = Vec::new();
    while let Some(f) = dec.read_next_frame().map_err(err)? {
        if let Some(limit) = max_pixels {
            let pixels = frame_pixels * (frames.len() as u64 + 1);
            if pixels > limit {
                return Err(Error::TooLarge { pixels, limit });
            }
        }
        let before = (f.dispose == DisposalMethod::Previous).then(|| canvas.clone());
        for y in 0..usize::from(f.height) {
            let cy = usize::from(f.top) + y;
            if cy >= usize::from(h) {
                break;
            }
            for x in 0..usize::from(f.width) {
                let cx = usize::from(f.left) + x;
                if cx >= usize::from(w) {
                    break;
                }
                let src = (y * usize::from(f.width) + x) * 4;
                if f.buffer[src + 3] >= 128 {
                    let dst = (cy * usize::from(w) + cx) * 4;
                    canvas[dst..dst + 3].copy_from_slice(&f.buffer[src..src + 3]);
                    canvas[dst + 3] = 255;
                }
            }
        }
        frames.push((
            Raster {
                w: u32::from(w),
                h: u32::from(h),
                rgba: canvas.clone(),
            },
            f.delay,
        ));
        match f.dispose {
            DisposalMethod::Background => {
                for y in usize::from(f.top)
                    ..(usize::from(f.top) + usize::from(f.height)).min(usize::from(h))
                {
                    for x in usize::from(f.left)
                        ..(usize::from(f.left) + usize::from(f.width)).min(usize::from(w))
                    {
                        let dst = (y * usize::from(w) + x) * 4;
                        canvas[dst..dst + 4].copy_from_slice(&[0, 0, 0, 0]);
                    }
                }
            }
            DisposalMethod::Previous => canvas = before.expect("saved"),
            _ => {}
        }
    }
    if frames.is_empty() {
        return Err(Error::Decode("GIF has no frames".into()));
    }
    // Normalise fully transparent pixels so equal pixels compare equal.
    for (r, _) in &mut frames {
        for p in r.rgba.chunks_exact_mut(4) {
            if p[3] == 0 {
                p.copy_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
    let repeat = (frames.len() > 1).then_some(repeat);
    Ok(Anim {
        w,
        h,
        repeat,
        frames,
    })
}

/// Merge a frame into the previous kept one when it is nearly identical.
/// Total duration is preserved. Returns the kept frames and the lowest
/// similarity accepted.
fn merge(frames: Vec<(Raster, u16)>, opts: &Options) -> (Vec<(Raster, u16)>, f64) {
    if opts.level.get() < MERGE_FROM_LEVEL || opts.lossless_only {
        return (frames, 1.0);
    }
    let threshold = 1.0 - (1.0 - opts.level.target_ssim()) / 4.0;
    let mut lowest = 1.0f64;
    let mut kept: Vec<(Raster, u16)> = Vec::new();
    for (r, d) in frames {
        if let Some((last, ld)) = kept.last_mut() {
            let s = ssim(last, &r);
            if s >= threshold && u32::from(*ld) + u32::from(d) <= u32::from(u16::MAX) {
                *ld += d;
                lowest = lowest.min(s);
                continue;
            }
        }
        kept.push((r, d));
    }
    (kept, lowest)
}

fn opaque_colors(frames: &[(Raster, u16)], cap: usize) -> Option<Vec<[u8; 3]>> {
    let mut map: HashMap<[u8; 3], ()> = HashMap::new();
    for (r, _) in frames {
        for p in r.rgba.chunks_exact(4) {
            if p[3] == 255 {
                map.insert([p[0], p[1], p[2]], ());
                if map.len() > cap {
                    return None;
                }
            }
        }
    }
    let mut v: Vec<[u8; 3]> = map.into_keys().collect();
    v.sort_unstable();
    Some(v)
}

type Lookup = Box<dyn Fn(&[u8]) -> u8>;

struct Palette {
    /// RGB entries, `len() <= 255`. The transparent index is `colors.len()`.
    colors: Vec<[u8; 3]>,
    lookup: Lookup,
}

fn exact_palette(colors: Vec<[u8; 3]>) -> Palette {
    let index: HashMap<[u8; 3], u8> = colors
        .iter()
        .enumerate()
        .map(|(i, c)| (*c, i as u8))
        .collect();
    Palette {
        colors,
        lookup: Box::new(move |p| index[&[p[0], p[1], p[2]]]),
    }
}

fn quantised_palette(frames: &[(Raster, u16)], n: usize) -> Palette {
    let total: usize = frames.iter().map(|(r, _)| r.rgba.len() / 4).sum();
    let stride = (total / 300_000).max(1);
    let mut sample = Vec::new();
    let mut i = 0usize;
    for (r, _) in frames {
        for p in r.rgba.chunks_exact(4) {
            if p[3] == 255 && i.is_multiple_of(stride) {
                sample.extend_from_slice(p);
            }
            i += 1;
        }
    }
    let nq = NeuQuant::new(3, n, &sample);
    let colors: Vec<[u8; 3]> = nq
        .color_map_rgb()
        .chunks_exact(3)
        .map(|c| [c[0], c[1], c[2]])
        .collect();
    Palette {
        colors,
        lookup: Box::new(move |p| nq.index_of(&[p[0], p[1], p[2], 255]) as u8),
    }
}

fn index_canvas(r: &Raster, pal: &Palette) -> Vec<u8> {
    let t = pal.colors.len() as u8;
    r.rgba
        .chunks_exact(4)
        .map(|p| if p[3] == 255 { (pal.lookup)(p) } else { t })
        .collect()
}

fn reconstruct(indices: &[u8], pal: &Palette, w: u32, h: u32) -> Raster {
    let mut rgba = Vec::with_capacity(indices.len() * 4);
    for &i in indices {
        match pal.colors.get(usize::from(i)) {
            Some(c) => rgba.extend_from_slice(&[c[0], c[1], c[2], 255]),
            None => rgba.extend_from_slice(&[0, 0, 0, 0]),
        }
    }
    Raster { w, h, rgba }
}

fn encode(
    anim: &Anim,
    kept: &[(Raster, u16)],
    pal: &Palette,
    indexed: &[Vec<u8>],
) -> Option<Vec<u8>> {
    let tidx = pal.colors.len() as u8;
    let (w, h) = (usize::from(anim.w), usize::from(anim.h));
    let size = (pal.colors.len() + 1).next_power_of_two().max(2);
    let mut flat: Vec<u8> = pal.colors.iter().flatten().copied().collect();
    flat.extend_from_slice(&[0, 0, 0]);
    flat.resize(size * 3, 0);

    // A pixel that turns transparent after being opaque cannot be expressed
    // with "keep" disposal, so those files use full canvases instead.
    let mut full = false;
    let mut prev: Option<&Vec<u8>> = None;
    for cur in indexed {
        if let Some(p) = prev {
            if p.iter().zip(cur).any(|(&a, &b)| a != tidx && b == tidx) {
                full = true;
            }
        }
        prev = Some(cur);
    }

    let mut out = Vec::new();
    {
        let mut enc = Encoder::new(&mut out, anim.w, anim.h, &flat).ok()?;
        if let Some(r) = anim.repeat {
            enc.set_repeat(r).ok()?;
        }
        let blank = vec![tidx; w * h];
        for (k, cur) in indexed.iter().enumerate() {
            let prev = if k == 0 { &blank } else { &indexed[k - 1] };
            let mut f = Frame {
                delay: kept[k].1,
                transparent: Some(tidx),
                ..Frame::default()
            };
            if full {
                f.width = anim.w;
                f.height = anim.h;
                f.dispose = DisposalMethod::Background;
                f.buffer = Cow::Owned(cur.clone());
            } else {
                let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0usize, 0usize);
                for y in 0..h {
                    for x in 0..w {
                        if cur[y * w + x] != prev[y * w + x] {
                            x0 = x0.min(x);
                            y0 = y0.min(y);
                            x1 = x1.max(x + 1);
                            y1 = y1.max(y + 1);
                        }
                    }
                }
                if x1 == 0 {
                    (x0, y0, x1, y1) = (0, 0, 1, 1);
                    f.buffer = Cow::Owned(vec![tidx]);
                } else {
                    let mut buf = Vec::with_capacity((x1 - x0) * (y1 - y0));
                    for y in y0..y1 {
                        for x in x0..x1 {
                            let i = y * w + x;
                            buf.push(if cur[i] == prev[i] { tidx } else { cur[i] });
                        }
                    }
                    f.buffer = Cow::Owned(buf);
                }
                f.left = x0 as u16;
                f.top = y0 as u16;
                f.width = (x1 - x0) as u16;
                f.height = (y1 - y0) as u16;
                f.dispose = DisposalMethod::Keep;
            }
            enc.write_frame(&f).ok()?;
        }
    }
    Some(out)
}

pub(crate) struct Gif {
    pub bytes: Vec<u8>,
    pub ssim: f64,
}

/// Number of frames, without compositing.
pub(crate) fn frame_count(input: &[u8]) -> Result<usize> {
    let mut dec = DecodeOptions::new()
        .read_info(Cursor::new(input))
        .map_err(err)?;
    let mut n = 0;
    while dec.read_next_frame().map_err(err)?.is_some() {
        n += 1;
    }
    Ok(n)
}

fn binarise(r: &mut Raster) {
    for p in r.rgba.chunks_exact_mut(4) {
        if p[3] >= 128 {
            p[3] = 255;
        } else {
            p.copy_from_slice(&[0, 0, 0, 0]);
        }
    }
}

/// Optimise a GIF file. With `resize_to` every frame is scaled first, and a
/// result is always produced (when the colour target cannot be met, the best
/// palette is used). Returns `None` only when `resize_to` is `None` and no
/// candidate meets the quality target.
pub(crate) fn optimize(
    input: &[u8],
    opts: &Options,
    resize_to: Option<(u32, u32)>,
) -> Result<Option<Gif>> {
    if opts.lossless_only {
        return Ok(None);
    }
    let mut anim = decode_frames(input, opts.max_input_pixels)?;
    if let Some((nw, nh)) = resize_to {
        for (r, _) in &mut anim.frames {
            *r = crate::resize::resize_raster(r, nw, nh);
            binarise(r);
        }
        anim.w = nw as u16;
        anim.h = nh as u16;
    }
    optimize_anim(anim, opts, resize_to.is_some())
}

/// Encode a single image as a GIF. Transparency is reduced to on/off. A
/// result is always produced.
pub(crate) fn from_raster(r: &Raster, opts: &Options) -> Result<Option<Gif>> {
    if opts.lossless_only || r.w > u32::from(u16::MAX) || r.h > u32::from(u16::MAX) {
        return Ok(None);
    }
    let mut frame = r.clone();
    binarise(&mut frame);
    let anim = Anim {
        w: r.w as u16,
        h: r.h as u16,
        repeat: None,
        frames: vec![(frame, 0)],
    };
    optimize_anim(anim, opts, true)
}

fn optimize_anim(mut anim: Anim, opts: &Options, force: bool) -> Result<Option<Gif>> {
    let (w, h) = (u32::from(anim.w), u32::from(anim.h));
    let (kept, merge_floor) = merge(std::mem::take(&mut anim.frames), opts);

    if let Some(colors) = opaque_colors(&kept, 255) {
        let pal = exact_palette(colors);
        let indexed: Vec<Vec<u8>> = kept.iter().map(|(r, _)| index_canvas(r, &pal)).collect();
        return Ok(encode(&anim, &kept, &pal, &indexed).map(|bytes| Gif {
            bytes,
            ssim: merge_floor,
        }));
    }

    let counts = [8usize, 16, 32, 64, 128, 255];
    let target = opts.level.target_ssim();
    let eval = |n: usize| {
        let pal = quantised_palette(&kept, n);
        let indexed: Vec<Vec<u8>> = kept.iter().map(|(r, _)| index_canvas(r, &pal)).collect();
        let (mut total, mut worst_chroma) = (0.0, 0.0f64);
        for ((r, _), idx) in kept.iter().zip(&indexed) {
            let approx = reconstruct(idx, &pal, w, h);
            total += ssim(r, &approx);
            worst_chroma = worst_chroma.max(crate::ssim::chroma_block_max(r, &approx));
        }
        let mean = total / kept.len() as f64;
        // Palette banding check, see Level::max_palette_chroma_error. A caller
        // that must get a result is not refused over it.
        if !force && worst_chroma > opts.level.max_palette_chroma_error() {
            return None;
        }
        let bytes = encode(&anim, &kept, &pal, &indexed)?;
        Some(Candidate {
            bytes,
            ssim: mean.min(merge_floor),
        })
    };
    let found = if force {
        lowest_passing_or_max(&counts, target, eval)
    } else {
        lowest_passing(&counts, target, eval)
    };
    Ok(found.map(|c| Gif {
        bytes: c.bytes,
        ssim: c.ssim,
    }))
}
