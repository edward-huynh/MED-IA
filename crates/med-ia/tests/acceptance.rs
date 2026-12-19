//! Acceptance tests from docs/policy.md.

use med_ia::{optimize, Format, Level, Options};
use med_ia_fixtures as fx;

fn opts(level: u8) -> Options {
    Options {
        level: Level::new(level).unwrap(),
        ..Options::default()
    }
}

fn pixels(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
    use image::ImageDecoder;
    let mut dec = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .unwrap()
        .into_decoder()
        .unwrap();
    let orientation = dec.orientation().unwrap();
    let mut img = image::DynamicImage::from_decoder(dec).unwrap();
    img.apply_orientation(orientation);
    let img = img.to_rgba8();
    (img.width(), img.height(), img.into_raw())
}

#[test]
fn never_larger_and_same_format_for_every_fixture_and_level() {
    for f in fx::all(false) {
        for level in [5u8, 30, 60, 100] {
            let out = optimize(&f.bytes, &opts(level))
                .unwrap_or_else(|e| panic!("{} L{level}: {e}", f.name));
            assert!(out.bytes.len() <= f.bytes.len(), "{} L{level} grew", f.name);
            assert_eq!(Format::detect(&out.bytes), Some(out.format), "{}", f.name);
            assert_eq!(Some(out.format), Format::detect(&f.bytes), "{}", f.name);
            if !out.changed {
                assert_eq!(out.bytes, f.bytes);
            }
        }
    }
}

#[test]
fn lossless_only_keeps_every_pixel() {
    let o = Options {
        lossless_only: true,
        ..opts(100)
    };
    for f in fx::all(false) {
        if f.name.ends_with(".webp") {
            continue;
        }
        let out = optimize(&f.bytes, &o).unwrap();
        let (_, _, a) = pixels(&f.bytes);
        let (_, _, b) = pixels(&out.bytes);
        assert_eq!(a, b, "{} changed pixels in lossless mode", f.name);
    }
}

#[test]
fn lossy_results_reach_their_quality_target() {
    for f in fx::all(false) {
        for level in [30u8, 60] {
            let out = optimize(&f.bytes, &opts(level)).unwrap();
            if out.changed {
                let target = Level::new(level).unwrap().target_ssim();
                assert!(
                    out.ssim >= target,
                    "{} L{level}: ssim {} < {target}",
                    f.name,
                    out.ssim
                );
            }
        }
    }
}

#[test]
fn some_fixtures_actually_shrink() {
    let mut shrunk = 0;
    for f in fx::all(false) {
        if optimize(&f.bytes, &opts(60)).unwrap().changed {
            shrunk += 1;
        }
    }
    assert!(shrunk >= 5, "only {shrunk} fixtures shrank");
}

#[test]
fn exif_orientation_is_applied_when_metadata_is_stripped() {
    let jpeg = fx::with_exif_orientation(&fx::encode_jpeg(&fx::photo_like(240, 320, 3), 85), 6);
    let (rw, rh, _) = pixels(&jpeg);
    assert_eq!((rw, rh), (320, 240), "reference decode applies orientation");
    for lossless_only in [true, false] {
        let o = Options {
            strip_metadata: true,
            lossless_only,
            ..opts(30)
        };
        let out = optimize(&jpeg, &o).unwrap();
        assert_eq!((out.width, out.height), (320, 240));
        let (w, h, _) = pixels(&out.bytes);
        assert_eq!((w, h), (320, 240), "lossless_only={lossless_only}");
    }
}

#[test]
fn exif_is_kept_by_default() {
    let jpeg = fx::with_exif_orientation(&fx::encode_jpeg(&fx::photo_like(240, 320, 3), 85), 6);
    let out = optimize(
        &jpeg,
        &Options {
            lossless_only: true,
            ..opts(30)
        },
    )
    .unwrap();
    assert!(out.bytes.windows(6).any(|w| w == b"Exif\0\0"));
}

#[test]
fn animated_gif_keeps_frames_and_duration() {
    let gif_bytes = fx::animated_gif(200, 120, 12, 80);
    let count_and_total = |bytes: &[u8]| {
        let mut o = gif::DecodeOptions::new();
        o.set_color_output(gif::ColorOutput::RGBA);
        let mut d = o.read_info(std::io::Cursor::new(bytes)).unwrap();
        let (mut n, mut total) = (0u32, 0u32);
        while let Some(f) = d.read_next_frame().unwrap() {
            n += 1;
            total += u32::from(f.delay);
        }
        (n, total)
    };
    let (n0, t0) = count_and_total(&gif_bytes);
    assert_eq!(n0, 12);
    for level in [30u8, 100] {
        let out = optimize(&gif_bytes, &opts(level)).unwrap();
        let (n, t) = count_and_total(&out.bytes);
        assert!(n >= 1 && n <= n0, "L{level} frames {n}");
        assert_eq!(t, t0, "L{level} duration changed");
    }
}

#[test]
fn garbage_is_an_error_not_silent() {
    assert!(optimize(b"not an image at all", &Options::default()).is_err());
    let mut broken = fx::encode_jpeg(&fx::photo_like(64, 64, 1), 80);
    broken.truncate(30);
    assert!(optimize(&broken, &Options::default()).is_err());
}

#[test]
fn icc_profile_blocks_lossy_jpeg() {
    // Fabricate an ICC segment right after SOI.
    let base = fx::encode_jpeg(&fx::photo_like(128, 128, 2), 95);
    let mut payload = b"ICC_PROFILE\0\x01\x01".to_vec();
    payload.extend_from_slice(&[0u8; 20]);
    let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE2];
    jpeg.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
    jpeg.extend_from_slice(&payload);
    jpeg.extend_from_slice(&base[2..]);
    let out = optimize(&jpeg, &opts(100)).unwrap();
    let (_, _, a) = pixels(&jpeg);
    let (_, _, b) = pixels(&out.bytes);
    assert_eq!(
        a, b,
        "pixels must not change when an ICC profile would be lost"
    );
}

/// A smooth gradient with fine noise: the kind of image where a small palette
/// bands into patches of another hue while the mean SSIM stays high.
fn smooth_warm_gradient(w: u32, h: u32) -> image::RgbImage {
    image::RgbImage::from_fn(w, h, |x, y| {
        let t = (x as f32 / w as f32 * 0.6 + y as f32 / h as f32 * 0.4).clamp(0.0, 1.0);
        let n = ((x * 7 + y * 13) % 5) as f32 - 2.0;
        image::Rgb([
            (70.0 + 120.0 * t + n) as u8,
            (35.0 + 60.0 * t + n) as u8,
            (20.0 + 30.0 * t + n) as u8,
        ])
    })
}

#[test]
fn palette_results_do_not_band_smooth_gradients_into_another_hue() {
    let png = fx::encode_png(&smooth_warm_gradient(512, 384).into());
    for level in [30u8, 60, 100] {
        let o = opts(level);
        let out = optimize(&png, &o).unwrap();
        let stats = med_ia::compare_detailed(&png, &out.bytes).unwrap();
        assert!(
            stats.chroma_max <= o.level.max_palette_chroma_error() + 1e-9,
            "L{level}: chroma_max {} > limit {}",
            stats.chroma_max,
            o.level.max_palette_chroma_error()
        );
    }
}
