//! Hostile and unusual inputs. Nothing here may panic, hang or balloon in
//! memory, and any Ok result must be a valid image.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::time::{Duration, Instant};

use med_ia::{optimize, Format, Level, Options, Size, Target};
use med_ia_fixtures as fx;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn option_sets() -> Vec<Options> {
    vec![
        Options::default(),
        Options {
            target: Target::Smallest,
            ..Options::default()
        },
        Options {
            target: Target::Format(Format::Webp),
            max_size: Some(Size::new(40, 40).unwrap()),
            ..Options::default()
        },
        Options {
            strip_metadata: true,
            level: Level::new(100).unwrap(),
            ..Options::default()
        },
        Options {
            target: Target::Format(Format::Gif),
            ..Options::default()
        },
        Options {
            lossless_only: true,
            ..Options::default()
        },
    ]
}

/// Run one call. Returns a description if it panicked, hung or returned an
/// invalid image.
fn check(input: &[u8], opts: &Options) -> Option<String> {
    let start = Instant::now();
    let result = catch_unwind(AssertUnwindSafe(|| optimize(input, opts)));
    let took = start.elapsed();
    match result {
        Err(p) => {
            let msg = p
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| p.downcast_ref::<String>().cloned())
                .unwrap_or_default();
            Some(format!("PANIC: {msg}"))
        }
        Ok(_) if took > Duration::from_secs(20) => Some(format!("SLOW: {took:?}")),
        Ok(Ok(out)) => {
            if !out.changed {
                return (out.bytes != input).then(|| "unchanged but bytes differ".to_string());
            }
            match decode_oriented(&out.bytes) {
                Ok((w, h)) if (w, h) == (out.width, out.height) => None,
                Ok((w, h)) => Some(format!(
                    "dims {w}x{h} != reported {}x{}",
                    out.width, out.height
                )),
                Err(e) => Some(format!("output does not decode: {e}")),
            }
        }
        Ok(Err(_)) => None,
    }
}

/// Dimensions as a viewer would show them: EXIF orientation applied.
fn decode_oriented(bytes: &[u8]) -> Result<(u32, u32), String> {
    use image::ImageDecoder;
    let mut dec = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| e.to_string())?
        .into_decoder()
        .map_err(|e| e.to_string())?;
    let o = dec.orientation().map_err(|e| e.to_string())?;
    let mut img = image::DynamicImage::from_decoder(dec).map_err(|e| e.to_string())?;
    img.apply_orientation(o);
    Ok((img.width(), img.height()))
}

fn bases() -> Vec<(&'static str, Vec<u8>)> {
    let photo = fx::photo_like(48, 32, 3);
    vec![
        ("jpeg", fx::encode_jpeg(&photo, 85)),
        (
            "jpeg-exif",
            fx::with_exif_orientation(&fx::encode_jpeg(&photo, 85), 6),
        ),
        ("png", fx::encode_png(&fx::ui_graphic(48, 32).into())),
        (
            "png-alpha",
            fx::encode_png(&fx::transparent_logo(48, 48).into()),
        ),
        ("gif", fx::animated_gif(48, 32, 4, 50)),
        ("webp", fx::encode_webp_lossy(&photo, 80.0)),
    ]
}

#[test]
fn truncations_and_byte_flips_never_panic() {
    // MED_IA_FUZZ_ROUNDS=40 runs a much longer campaign.
    let rounds: usize = std::env::var("MED_IA_FUZZ_ROUNDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    let sets = option_sets();
    let mut failures = Vec::new();
    let mut calls = 0;
    for (name, base) in bases() {
        let mut rng = Rng(0x9E37_79B9_7F4A_7C15 ^ (name.len() as u64) ^ ((rounds as u64) << 32));
        // Every short prefix, then spread-out cut points.
        let mut cuts: Vec<usize> = (0..base.len().min(80)).collect();
        for k in 1..40 {
            cuts.push(base.len() * k / 40);
        }
        for cut in cuts {
            let opts = &sets[calls % sets.len()];
            calls += 1;
            if let Some(why) = check(&base[..cut], opts) {
                failures.push(format!("{name} truncated to {cut}: {why}"));
            }
        }
        // Random corruption, half of it aimed at the header.
        for i in 0..250 * rounds {
            let mut data = base.clone();
            for _ in 0..1 + rng.below(8) {
                let pos = if rng.below(2) == 0 {
                    rng.below(data.len().min(200))
                } else {
                    rng.below(data.len())
                };
                data[pos] = rng.next() as u8;
            }
            let opts = &sets[(calls + i) % sets.len()];
            calls += 1;
            if let Some(why) = check(&data, opts) {
                failures.push(format!(
                    "{name} mutation #{i} (set {}): {why}",
                    (calls - 1) % sets.len()
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {calls} calls failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn trivial_sizes_work() {
    for (w, h) in [(1u32, 1u32), (1, 50), (50, 1), (2, 2), (7, 9), (9, 7)] {
        let photo = fx::photo_like(w, h, 1);
        let inputs = [
            fx::encode_jpeg(&photo, 90),
            fx::encode_png(&photo.clone().into()),
            fx::encode_webp_lossy(&photo, 80.0),
        ];
        for input in &inputs {
            for opts in option_sets() {
                if let Some(why) = check(input, &opts) {
                    panic!("{w}x{h}: {why}");
                }
            }
        }
    }
}

#[test]
fn resizing_extreme_aspect_ratios() {
    let wide = fx::encode_png(&fx::ui_graphic(2000, 4).into());
    let tall = fx::encode_png(&fx::ui_graphic(4, 2000).into());
    for input in [&wide, &tall] {
        let opts = Options {
            max_size: Some(Size::new(100, 100).unwrap()),
            ..Options::default()
        };
        let out = optimize(input, &opts).unwrap();
        assert!(out.width >= 1 && out.height >= 1 && out.width <= 100 && out.height <= 100);
    }
}

// ---- valid but unusual images ----

fn valid(name: &str, bytes: &[u8]) {
    let mut failures = Vec::new();
    for (i, opts) in option_sets().iter().enumerate() {
        let r = catch_unwind(AssertUnwindSafe(|| optimize(bytes, opts)));
        match r {
            Err(_) => failures.push(format!("set {i}: PANIC")),
            Ok(Err(e)) => {
                // Explicit refusals are fine (lossless with gif, and so on).
                let msg = e.to_string();
                let expected = msg.contains("lossless_only") || msg.contains("animated");
                if !expected {
                    failures.push(format!("set {i}: {msg}"));
                }
            }
            Ok(Ok(out)) => {
                if out.changed && image::load_from_memory(&out.bytes).is_err() {
                    failures.push(format!("set {i}: output does not decode"));
                }
            }
        }
    }
    assert!(failures.is_empty(), "{name}: {}", failures.join("; "));
}

#[test]
fn grey_and_alpha_png_variants() {
    use image::{ImageBuffer, ImageEncoder};
    let enc = |color: image::ExtendedColorType, w: u32, h: u32, data: &[u8]| {
        let mut out = Vec::new();
        image::codecs::png::PngEncoder::new(&mut out)
            .write_image(data, w, h, color)
            .unwrap();
        out
    };
    let (w, h) = (40u32, 30u32);
    let l8: Vec<u8> = (0..w * h).map(|i| (i * 7 % 256) as u8).collect();
    valid("png luma8", &enc(image::ExtendedColorType::L8, w, h, &l8));
    let la8: Vec<u8> = (0..w * h)
        .flat_map(|i| [(i * 7 % 256) as u8, if i % 5 == 0 { 0 } else { 255 }])
        .collect();
    valid(
        "png luma-alpha8",
        &enc(image::ExtendedColorType::La8, w, h, &la8),
    );
    let rgb16: Vec<u8> = (0..w * h * 3)
        .flat_map(|i| ((i * 257) as u16).to_ne_bytes())
        .collect();
    valid(
        "png rgb16",
        &enc(image::ExtendedColorType::Rgb16, w, h, &rgb16),
    );
    let rgba16: Vec<u8> = (0..w * h * 4)
        .flat_map(|i| ((i * 131) as u16).to_ne_bytes())
        .collect();
    valid(
        "png rgba16",
        &enc(image::ExtendedColorType::Rgba16, w, h, &rgba16),
    );
    let _: Option<ImageBuffer<image::Luma<u8>, Vec<u8>>> = None;
}

#[test]
fn indexed_png_with_transparency() {
    let (w, h) = (32u32, 32u32);
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, w, h);
        e.set_color(png::ColorType::Indexed);
        e.set_depth(png::BitDepth::Eight);
        e.set_palette(vec![255, 0, 0, 0, 255, 0, 0, 0, 255, 9, 9, 9]);
        e.set_trns(vec![255, 128, 255, 0]);
        let mut wr = e.write_header().unwrap();
        let data: Vec<u8> = (0..w * h).map(|i| (i % 4) as u8).collect();
        wr.write_image_data(&data).unwrap();
    }
    valid("png indexed+trns", &out);
}

#[test]
fn jpeg_variants_grey_progressive_cmyk() {
    use turbojpeg::{Compressor, Image, PixelFormat, Subsamp};
    let (w, h) = (48usize, 32usize);
    let rgb: Vec<u8> = (0..w * h * 3).map(|i| (i * 13 % 251) as u8).collect();
    // progressive
    let mut c = Compressor::new().unwrap();
    c.set_quality(80).unwrap();
    c.set_progressive(true).unwrap();
    let prog = c
        .compress_to_vec(Image {
            pixels: rgb.as_slice(),
            width: w,
            pitch: w * 3,
            height: h,
            format: PixelFormat::RGB,
        })
        .unwrap();
    valid("jpeg progressive", &prog);
    // greyscale
    let grey: Vec<u8> = (0..w * h).map(|i| (i * 5 % 256) as u8).collect();
    let mut c = Compressor::new().unwrap();
    c.set_quality(80).unwrap();
    c.set_subsamp(Subsamp::Gray).unwrap();
    let g = c
        .compress_to_vec(Image {
            pixels: grey.as_slice(),
            width: w,
            pitch: w,
            height: h,
            format: PixelFormat::GRAY,
        })
        .unwrap();
    valid("jpeg grey", &g);
    // 4:4:4 and 4:1:1
    for sub in [Subsamp::None, Subsamp::Sub4x1, Subsamp::Sub1x2] {
        let mut c = Compressor::new().unwrap();
        c.set_quality(75).unwrap();
        c.set_subsamp(sub).unwrap();
        let j = c
            .compress_to_vec(Image {
                pixels: rgb.as_slice(),
                width: w,
                pitch: w * 3,
                height: h,
                format: PixelFormat::RGB,
            })
            .unwrap();
        valid(&format!("jpeg {sub:?}"), &j);
    }
}

#[test]
fn webp_lossless_with_alpha_and_odd_sizes() {
    let (w, h) = (33u32, 17u32);
    let rgba: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            [
                (i * 3) as u8,
                (i * 5) as u8,
                (i * 7) as u8,
                if i % 3 == 0 { 0 } else { 255 },
            ]
        })
        .collect();
    let lossless = webp::Encoder::from_rgba(&rgba, w, h)
        .encode_lossless()
        .to_vec();
    valid("webp lossless alpha", &lossless);
    let lossy = webp::Encoder::from_rgba(&rgba, w, h).encode(70.0).to_vec();
    valid("webp lossy alpha", &lossy);
}

#[test]
fn gif_with_transparency_and_disposal_modes() {
    use gif::{DisposalMethod, Encoder, Frame, Repeat};
    for dispose in [
        DisposalMethod::Keep,
        DisposalMethod::Background,
        DisposalMethod::Previous,
        DisposalMethod::Any,
    ] {
        let (w, h) = (40u16, 30u16);
        let mut out = Vec::new();
        {
            let palette = [255, 0, 0, 0, 255, 0, 0, 0, 255, 0, 0, 0];
            let mut e = Encoder::new(&mut out, w, h, &palette).unwrap();
            e.set_repeat(Repeat::Infinite).unwrap();
            for k in 0..4u16 {
                let (fw, fh) = (20u16, 15u16);
                let buf: Vec<u8> = (0..fw * fh)
                    .map(|i| if (i + k) % 7 == 0 { 3 } else { (i % 3) as u8 })
                    .collect();
                let f = Frame {
                    width: fw,
                    height: fh,
                    left: k * 5,
                    top: k * 3,
                    delay: 10,
                    dispose,
                    transparent: Some(3),
                    buffer: std::borrow::Cow::Owned(buf),
                    ..Frame::default()
                };
                e.write_frame(&f).unwrap();
            }
        }
        valid(&format!("gif transparent {dispose:?}"), &out);
    }
}

// ---- hostile headers ----

#[test]
fn header_claiming_a_huge_image_is_refused_quickly_and_cheaply() {
    // A valid PNG signature and IHDR for 60000x60000, then nothing.
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::new();
    ihdr.extend_from_slice(&60000u32.to_be_bytes());
    ihdr.extend_from_slice(&60000u32.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]);
    png.extend_from_slice(&13u32.to_be_bytes());
    png.extend_from_slice(b"IHDR");
    png.extend_from_slice(&ihdr);
    png.extend_from_slice(&[0, 0, 0, 0]); // CRC placeholder: wrong on purpose
    let start = Instant::now();
    let r = optimize(&png, &Options::default());
    assert!(r.is_err());
    assert!(
        start.elapsed() < Duration::from_secs(5),
        "took {:?}",
        start.elapsed()
    );
}

#[test]
fn many_frame_gif_is_capped_by_the_pixel_limit() {
    // 100 frames of 200x200 = 4 million pixels; a limit of 1 million must refuse.
    let gif = fx::animated_gif(200, 200, 100, 20);
    let opts = Options {
        max_input_pixels: Some(1_000_000),
        ..Options::default()
    };
    assert!(matches!(
        optimize(&gif, &opts),
        Err(med_ia::Error::TooLarge { .. })
    ));
}
