//! Format conversion and resizing: the contracts from docs/policy.md.

use med_ia::{optimize, Error, Format, Level, Options, Size, Target};
use med_ia_fixtures as fx;

fn dims(bytes: &[u8]) -> (u32, u32) {
    use image::ImageDecoder;
    let mut dec = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .unwrap()
        .into_decoder()
        .unwrap();
    let o = dec.orientation().unwrap();
    let mut img = image::DynamicImage::from_decoder(dec).unwrap();
    img.apply_orientation(o);
    (img.width(), img.height())
}

fn to(t: &str) -> Options {
    Options {
        target: t.parse().unwrap(),
        ..Options::default()
    }
}

fn size(s: &str) -> Options {
    Options {
        max_size: Some(s.parse().unwrap()),
        ..Options::default()
    }
}

#[test]
fn every_static_pair_converts_to_the_requested_format() {
    let sources = [
        ("photo-q92.jpg", Format::Jpeg),
        ("ui.png", Format::Png),
        ("logo-alpha.png", Format::Png),
        ("photo-q80.webp", Format::Webp),
    ];
    let all = fx::all(false);
    for (name, _) in sources {
        let input = &all.iter().find(|f| f.name == name).unwrap().bytes;
        for target in ["jpeg", "png", "webp", "gif"] {
            let out =
                optimize(input, &to(target)).unwrap_or_else(|e| panic!("{name}->{target}: {e}"));
            assert_eq!(
                Some(out.format),
                Format::detect(&out.bytes),
                "{name}->{target}"
            );
            assert_eq!(
                out.format.extension() == "jpg",
                target == "jpeg",
                "{name}->{target}"
            );
            assert_eq!(dims(&out.bytes), (out.width, out.height));
        }
    }
}

#[test]
fn explicit_type_is_honoured_even_when_larger_and_says_so() {
    let jpeg = fx::encode_jpeg(&fx::photo_like(256, 192, 9), 60);
    let out = optimize(&jpeg, &to("png")).unwrap();
    assert_eq!(out.format, Format::Png);
    assert!(out.changed);
    assert!(
        out.larger_than_input,
        "a PNG of a noisy JPEG should be larger"
    );
    assert!(out.bytes.len() > jpeg.len());
}

#[test]
fn same_type_behaves_like_keep() {
    let jpeg = fx::encode_jpeg(&fx::photo_like(512, 384, 4), 92);
    let a = optimize(&jpeg, &to("jpeg")).unwrap();
    let b = optimize(&jpeg, &Options::default()).unwrap();
    assert_eq!(a.bytes, b.bytes);
    assert!(a.bytes.len() < jpeg.len() && !a.larger_than_input);
}

#[test]
fn transparency_is_flattened_onto_the_background_for_jpeg() {
    let logo = fx::encode_png(&fx::transparent_logo(128, 128).into());
    let white = optimize(&logo, &to("jpeg")).unwrap();
    let black = optimize(
        &logo,
        &Options {
            background: [0, 0, 0],
            ..to("jpeg")
        },
    )
    .unwrap();
    let corner = |b: &[u8]| {
        image::load_from_memory(b)
            .unwrap()
            .to_rgb8()
            .get_pixel(0, 0)
            .0
    };
    assert!(
        corner(&white.bytes).iter().all(|&c| c > 240),
        "{:?}",
        corner(&white.bytes)
    );
    assert!(
        corner(&black.bytes).iter().all(|&c| c < 15),
        "{:?}",
        corner(&black.bytes)
    );
}

#[test]
fn alpha_survives_png_and_webp_conversion() {
    let logo = fx::encode_png(&fx::transparent_logo(128, 128).into());
    for t in ["png", "webp"] {
        let out = optimize(&logo, &to(t)).unwrap();
        let px = image::load_from_memory(&out.bytes).unwrap().to_rgba8();
        assert_eq!(
            px.get_pixel(0, 0).0[3],
            0,
            "{t}: corner must stay transparent"
        );
        assert_eq!(
            px.get_pixel(64, 64).0[3],
            255,
            "{t}: centre must stay opaque"
        );
    }
}

#[test]
fn animated_gif_cannot_become_a_static_format_but_can_stay_gif() {
    let gif = fx::animated_gif(120, 80, 6, 50);
    for t in ["png", "jpeg", "webp"] {
        assert!(
            matches!(optimize(&gif, &to(t)), Err(Error::Unsupported(_))),
            "{t}"
        );
    }
    assert!(optimize(&gif, &to("gif")).is_ok());
    // Auto never errors: animated images are just optimised in place.
    let out = optimize(&gif, &to("auto")).unwrap();
    assert_eq!(out.format, Format::Gif);
}

#[test]
fn auto_returns_the_smallest_and_never_more_than_the_input() {
    for f in fx::all(false) {
        let out = optimize(&f.bytes, &to("auto")).unwrap();
        assert!(out.bytes.len() <= f.bytes.len(), "{}", f.name);
        assert_eq!(Some(out.format), Format::detect(&out.bytes));
        // It must be at least as good as keeping the format.
        let kept = optimize(&f.bytes, &Options::default()).unwrap();
        assert!(
            out.bytes.len() <= kept.bytes.len(),
            "{}: auto {} > keep {}",
            f.name,
            out.bytes.len(),
            kept.bytes.len()
        );
    }
}

#[test]
fn auto_turns_a_flat_graphic_png_into_something_smaller() {
    let ui = fx::encode_png(&fx::ui_graphic(640, 360).into());
    let out = optimize(&ui, &to("auto")).unwrap();
    assert!(out.bytes.len() < ui.len() / 2);
}

// ---- resize ----

#[test]
fn presets_fit_inside_their_box_for_landscape_portrait_and_square() {
    let cases = [
        ((3000u32, 2000u32), "hd", (1080u32, 720u32)),
        ((2000, 3000), "hd", (720, 1080)),
        ((2500, 2500), "hd", (720, 720)),
        ((2400, 1350), "fhd", (1920, 1080)),
        ((1350, 2400), "fhd", (1080, 1920)),
    ];
    for ((w, h), preset, expect) in cases {
        let jpeg = fx::encode_jpeg(&fx::photo_like(w, h, 2), 85);
        let out = optimize(&jpeg, &size(preset)).unwrap();
        assert_eq!((out.width, out.height), expect, "{w}x{h} {preset}");
        assert_eq!(dims(&out.bytes), expect);
        assert_eq!(out.format, Format::Jpeg);
        assert!(out.changed);
    }
}

#[test]
fn images_inside_the_box_are_not_enlarged_or_touched() {
    let jpeg = fx::encode_jpeg(&fx::photo_like(640, 480, 2), 85);
    let a = optimize(&jpeg, &size("4k")).unwrap();
    let b = optimize(&jpeg, &Options::default()).unwrap();
    assert_eq!((a.width, a.height), (640, 480));
    assert_eq!(a.bytes, b.bytes, "no resize needed means the usual path");
}

#[test]
fn custom_box_and_the_2k_definition() {
    let png = fx::encode_png(&fx::ui_graphic(3000, 1000).into());
    let out = optimize(&png, &size("2k")).unwrap();
    assert_eq!((out.width, out.height), (2560, 853));
    let out = optimize(
        &png,
        &Options {
            max_size: Some(Size::new(600, 600).unwrap()),
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!((out.width, out.height), (600, 200));
}

#[test]
fn resize_keeps_the_format_for_every_static_type_and_matches_the_content() {
    for f in fx::all(false) {
        if f.name == "anim.gif" {
            continue;
        }
        let input = Format::detect(&f.bytes).unwrap();
        let out =
            optimize(&f.bytes, &size("1280x40")).unwrap_or_else(|e| panic!("{}: {e}", f.name));
        assert_eq!(out.format, input, "{}", f.name);
        assert!(out.height <= 40 || out.width <= 40);
        assert_eq!(dims(&out.bytes), (out.width, out.height), "{}", f.name);
    }
}

#[test]
fn exif_rotation_counts_before_the_box_is_applied() {
    // 240x320 stored, EXIF 6 makes it 320x240 landscape.
    let jpeg = fx::with_exif_orientation(&fx::encode_jpeg(&fx::photo_like(240, 320, 3), 90), 6);
    let out = optimize(
        &jpeg,
        &Options {
            max_size: Some(Size::new(160, 160).unwrap()),
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!((out.width, out.height), (160, 120));
    assert_eq!(dims(&out.bytes), (160, 120));
}

#[test]
fn quality_is_measured_against_the_resized_image() {
    let png = fx::encode_png(&fx::photo_like(1200, 800, 6).into());
    let out = optimize(
        &png,
        &Options {
            level: Level::new(30).unwrap(),
            max_size: Some(Size::HD),
            ..Options::default()
        },
    )
    .unwrap();
    assert!(
        out.ssim >= Level::new(30).unwrap().target_ssim() - 1e-9,
        "{}",
        out.ssim
    );
}

#[test]
fn animated_gif_resizes_frame_by_frame_and_keeps_duration() {
    let gif = fx::animated_gif(400, 240, 8, 60);
    let out = optimize(&gif, &size("200x200")).unwrap();
    assert_eq!(out.format, Format::Gif);
    assert_eq!((out.width, out.height), (200, 120));
    let mut o = gif::DecodeOptions::new();
    o.set_color_output(gif::ColorOutput::RGBA);
    let mut d = o.read_info(std::io::Cursor::new(&out.bytes)).unwrap();
    assert_eq!((d.width(), d.height()), (200, 120));
    let (mut n, mut total) = (0, 0u32);
    while let Some(f) = d.read_next_frame().unwrap() {
        n += 1;
        total += u32::from(f.delay);
    }
    assert!((1..=8).contains(&n));
    assert_eq!(total, 8 * 6, "total duration must not change");
}

#[test]
fn resize_and_convert_together() {
    let png = fx::encode_png(&fx::ui_graphic(3840, 2160).into());
    let out = optimize(
        &png,
        &Options {
            target: Target::Format(Format::Webp),
            max_size: Some(Size::FHD),
            ..Options::default()
        },
    )
    .unwrap();
    assert_eq!(out.format, Format::Webp);
    assert_eq!((out.width, out.height), (1920, 1080));
    assert_eq!(dims(&out.bytes), (1920, 1080));
    assert!(out.bytes.len() < png.len());
}

// ---- refusals and limits ----

#[test]
fn lossless_only_refuses_pixel_changing_requests() {
    let jpeg = fx::encode_jpeg(&fx::photo_like(2000, 1000, 1), 85);
    let lossless = Options {
        lossless_only: true,
        ..Options::default()
    };
    assert!(matches!(
        optimize(
            &jpeg,
            &Options {
                max_size: Some(Size::HD),
                ..lossless.clone()
            }
        ),
        Err(Error::Unsupported(_))
    ));
    assert!(matches!(
        optimize(
            &jpeg,
            &Options {
                target: Target::Format(Format::Gif),
                ..lossless.clone()
            }
        ),
        Err(Error::Unsupported(_))
    ));
    // PNG and lossless WebP are fine and keep every pixel.
    let out = optimize(
        &jpeg,
        &Options {
            target: Target::Format(Format::Png),
            ..lossless
        },
    )
    .unwrap();
    assert_eq!(out.format, Format::Png);
}

#[test]
fn pixel_limit_rejects_big_images_before_decoding_them() {
    let png = fx::encode_png(&fx::ui_graphic(1000, 1000).into());
    let tight = Options {
        max_input_pixels: Some(500_000),
        ..Options::default()
    };
    assert!(matches!(
        optimize(&png, &tight),
        Err(Error::TooLarge { .. })
    ));
    let off = Options {
        max_input_pixels: None,
        ..Options::default()
    };
    assert!(optimize(&png, &off).is_ok());
}

#[test]
fn a_non_srgb_profile_needs_consent_to_be_dropped() {
    // JPEG with a fake wide-gamut ICC profile.
    let base = fx::encode_jpeg(&fx::photo_like(1000, 800, 2), 90);
    let mut profile = vec![0u8; 400];
    profile[16..20].copy_from_slice(b"RGB ");
    profile[100..112].copy_from_slice(b"Display P3 x");
    let mut body = b"ICC_PROFILE\0\x01\x01".to_vec();
    body.extend_from_slice(&profile);
    let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE2];
    jpeg.extend_from_slice(&((body.len() + 2) as u16).to_be_bytes());
    jpeg.extend_from_slice(&body);
    jpeg.extend_from_slice(&base[2..]);

    assert!(matches!(
        optimize(&jpeg, &size("hd")),
        Err(Error::ColorProfile)
    ));
    assert!(matches!(
        optimize(&jpeg, &to("webp")),
        Err(Error::ColorProfile)
    ));
    let consent = Options {
        strip_metadata: true,
        ..size("hd")
    };
    assert!(optimize(&jpeg, &consent).is_ok());
    // Without a pixel change nothing is lost, so no consent is needed.
    assert!(optimize(&jpeg, &Options::default()).is_ok());
    // Auto quietly skips conversions it cannot do safely.
    let out = optimize(&jpeg, &to("auto")).unwrap();
    assert_eq!(out.format, Format::Jpeg);
}
