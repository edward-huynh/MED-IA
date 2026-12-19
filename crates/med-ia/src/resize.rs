//! Downscaling to fit a box. See `Size` for the box semantics.

use image::imageops::{resize, FilterType};
use image::RgbaImage;

use crate::options::Size;
use crate::raster::Raster;

/// New dimensions for an image of `w` x `h` in `size`, or `None` when the
/// image already fits. The result keeps the aspect ratio and orientation.
pub(crate) fn fit(w: u32, h: u32, size: Size) -> Option<(u32, u32)> {
    let (box_long, box_short) = (size.width.max(size.height), size.width.min(size.height));
    let (long, short) = (w.max(h), w.min(h));
    if long <= box_long && short <= box_short {
        return None;
    }
    let scale =
        (f64::from(box_long) / f64::from(long)).min(f64::from(box_short) / f64::from(short));
    let scaled = |v: u32, limit: u32| ((f64::from(v) * scale).round() as u32).clamp(1, limit);
    // Rounding can overshoot the box by a pixel, so clamp each side to it.
    let (nw, nh) = if w >= h {
        (scaled(w, box_long), scaled(h, box_short))
    } else {
        (scaled(w, box_short), scaled(h, box_long))
    };
    Some((nw, nh))
}

/// Lanczos3 downscale. Colours are weighted by alpha so transparent edges do
/// not pick up halos.
pub(crate) fn resize_raster(r: &Raster, nw: u32, nh: u32) -> Raster {
    let alpha = r.has_alpha();
    let mut data = r.rgba.clone();
    if alpha {
        for p in data.chunks_exact_mut(4) {
            let a = u32::from(p[3]);
            for c in &mut p[..3] {
                *c = ((u32::from(*c) * a + 127) / 255) as u8;
            }
        }
    }
    let img = RgbaImage::from_raw(r.w, r.h, data).expect("buffer matches dimensions");
    let mut out = resize(&img, nw, nh, FilterType::Lanczos3).into_raw();
    if alpha {
        for p in out.chunks_exact_mut(4) {
            let a = u32::from(p[3]);
            for c in &mut p[..3] {
                // Fully transparent pixels would divide by zero: make them black.
                *c = (u32::from(*c) * 255 + a / 2)
                    .checked_div(a)
                    .map_or(0, |v| v.min(255) as u8);
            }
        }
    }
    Raster {
        w: nw,
        h: nh,
        rgba: out,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_small_images_alone() {
        assert_eq!(fit(1920, 1080, Size::FHD), None);
        assert_eq!(fit(800, 600, Size::FHD), None);
        assert_eq!(fit(1080, 1920, Size::FHD), None, "portrait of the same box");
    }

    #[test]
    fn landscape_and_portrait_scale_the_same_way() {
        assert_eq!(fit(3840, 2160, Size::FHD), Some((1920, 1080)));
        assert_eq!(fit(2160, 3840, Size::FHD), Some((1080, 1920)));
        assert_eq!(fit(7680, 4320, Size::UHD), Some((3840, 2160)));
    }

    #[test]
    fn keeps_aspect_ratio_and_stays_inside() {
        assert_eq!(fit(4000, 3000, Size::FHD), Some((1440, 1080)));
        assert_eq!(fit(3000, 3000, Size::FHD), Some((1080, 1080)));
        assert_eq!(fit(10_000, 100, Size::FHD), Some((1920, 19)));
        assert_eq!(fit(100_000, 10, Size::FHD), Some((1920, 1)));
        for (w, h) in [(4001, 2999), (2999, 4001), (5000, 1234), (1235, 5001)] {
            let (nw, nh) = fit(w, h, Size::HD).unwrap();
            assert!(
                nw.max(nh) <= 1280 && nw.min(nh) <= 720,
                "{w}x{h} -> {nw}x{nh}"
            );
        }
    }

    #[test]
    fn a_custom_box_is_orientation_free() {
        let a = fit(2000, 1000, Size::new(1000, 500).unwrap());
        let b = fit(2000, 1000, Size::new(500, 1000).unwrap());
        assert_eq!(a, Some((1000, 500)));
        assert_eq!(a, b);
    }

    #[test]
    fn transparent_edges_do_not_grow_halos() {
        // Opaque red disc on a transparent background, scaled down.
        let n = 64u32;
        let mut rgba = Vec::new();
        for y in 0..n {
            for x in 0..n {
                let inside = (x as i32 - 32).pow(2) + (y as i32 - 32).pow(2) < 24 * 24;
                rgba.extend_from_slice(if inside {
                    &[255, 0, 0, 255]
                } else {
                    &[0, 0, 0, 0]
                });
            }
        }
        let small = resize_raster(&Raster { w: n, h: n, rgba }, 16, 16);
        for p in small.rgba.chunks_exact(4) {
            if p[3] > 0 {
                assert!(
                    p[0] >= 240 && p[1] <= 15 && p[2] <= 15,
                    "dark fringe: {p:?}"
                );
            }
        }
    }
}
