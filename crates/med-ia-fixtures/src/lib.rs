//! Deterministic synthetic images. No third-party image data is used, so the
//! repository stays free of licensing questions.

use image::codecs::gif::{GifEncoder, Repeat};
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{Delay, Frame, ImageEncoder, RgbImage, RgbaImage};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as u32
    }
    fn unit(&mut self) -> f32 {
        (self.next() % 10_000) as f32 / 10_000.0
    }
}

/// Smooth colour fields plus fine noise, standing in for a photograph.
pub fn photo_like(w: u32, h: u32, seed: u64) -> RgbImage {
    let mut rng = Rng(seed | 1);
    let (fx, fy) = (0.004 + rng.unit() * 0.01, 0.004 + rng.unit() * 0.01);
    RgbImage::from_fn(w, h, |x, y| {
        let (xf, yf) = (x as f32, y as f32);
        let base = ((xf * fx).sin() + (yf * fy).cos() + ((xf + yf) * 0.002).sin()) / 3.0;
        let noise = (rng.unit() - 0.5) * 14.0;
        let v = |k: f32| (128.0 + 110.0 * (base * k).sin() + noise).clamp(0.0, 255.0) as u8;
        image::Rgb([v(1.0), v(1.7), v(2.3)])
    })
}

/// Flat colours, hard edges, thin lines and text-like blocks, like a
/// screenshot or a poster.
pub fn ui_graphic(w: u32, h: u32) -> RgbImage {
    let mut img = RgbImage::from_pixel(w, h, image::Rgb([245, 246, 250]));
    let mut rng = Rng(7);
    let rect = |img: &mut RgbImage, x0: u32, y0: u32, rw: u32, rh: u32, c: [u8; 3]| {
        for y in y0..(y0 + rh).min(h) {
            for x in x0..(x0 + rw).min(w) {
                img.put_pixel(x, y, image::Rgb(c));
            }
        }
    };
    rect(&mut img, 0, 0, w, h / 10, [30, 60, 120]);
    for i in 0..(h / 20).max(1) {
        let y = h / 8 + i * 18;
        let mut x = w / 16;
        while x < w - w / 8 {
            let len = 6 + rng.next() % 40;
            rect(&mut img, x, y, len, 8, [40, 40, 48]);
            x += len + 6;
        }
    }
    for i in 0..6u32 {
        rect(
            &mut img,
            w / 16 + i * (w / 8),
            h / 2,
            w / 10,
            h / 5,
            [(40 * i) as u8, 160, 255 - (30 * i) as u8],
        );
    }
    for y in 0..h / 12 {
        for x in 0..w {
            let t = (x * 255 / w.max(1)) as u8;
            img.put_pixel(x, h - 1 - y, image::Rgb([t, 90, 255 - t]));
        }
    }
    img
}

/// RGBA graphic with a transparent background and a soft shadow.
pub fn transparent_logo(w: u32, h: u32) -> RgbaImage {
    RgbaImage::from_fn(w, h, |x, y| {
        let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
        let d =
            (((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt()) / (w.min(h) as f32 / 2.0);
        if d < 0.7 {
            image::Rgba([220, 40, 60, 255])
        } else if d < 1.0 {
            image::Rgba([0, 0, 0, ((1.0 - d) / 0.3 * 120.0) as u8])
        } else {
            image::Rgba([0, 0, 0, 0])
        }
    })
}

pub fn encode_jpeg(img: &RgbImage, quality: u8) -> Vec<u8> {
    let mut out = Vec::new();
    JpegEncoder::new_with_quality(&mut out, quality)
        .encode_image(img)
        .expect("jpeg encode");
    out
}

pub fn encode_png(img: &image::DynamicImage) -> Vec<u8> {
    let rgba = img.to_rgba8();
    let mut out = Vec::new();
    if img.color().has_alpha() {
        PngEncoder::new(&mut out)
            .write_image(
                rgba.as_raw(),
                rgba.width(),
                rgba.height(),
                image::ExtendedColorType::Rgba8,
            )
            .expect("png encode");
    } else {
        let rgb = img.to_rgb8();
        PngEncoder::new(&mut out)
            .write_image(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                image::ExtendedColorType::Rgb8,
            )
            .expect("png encode");
    }
    out
}

pub fn encode_webp_lossy(img: &RgbImage, quality: f32) -> Vec<u8> {
    let enc = webp::Encoder::from_rgb(img.as_raw(), img.width(), img.height());
    enc.encode(quality).to_vec()
}

/// Insert an EXIF APP1 segment carrying only the orientation tag.
pub fn with_exif_orientation(jpeg: &[u8], orientation: u16) -> Vec<u8> {
    let mut tiff = Vec::new();
    tiff.extend_from_slice(b"MM\x00\x2A\x00\x00\x00\x08"); // big endian, IFD at 8
    tiff.extend_from_slice(&1u16.to_be_bytes()); // one entry
    tiff.extend_from_slice(&0x0112u16.to_be_bytes()); // Orientation
    tiff.extend_from_slice(&3u16.to_be_bytes()); // SHORT
    tiff.extend_from_slice(&1u32.to_be_bytes());
    tiff.extend_from_slice(&orientation.to_be_bytes());
    tiff.extend_from_slice(&[0, 0]);
    tiff.extend_from_slice(&0u32.to_be_bytes()); // no next IFD
    let mut payload = b"Exif\0\0".to_vec();
    payload.extend_from_slice(&tiff);
    let mut out = vec![0xFF, 0xD8, 0xFF, 0xE1];
    out.extend_from_slice(&((payload.len() + 2) as u16).to_be_bytes());
    out.extend_from_slice(&payload);
    out.extend_from_slice(&jpeg[2..]);
    out
}

/// Animated GIF: a coloured square moving over a gradient background.
pub fn animated_gif(w: u32, h: u32, frames: u32, delay_ms: u32) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = GifEncoder::new(&mut out);
        enc.set_repeat(Repeat::Infinite).expect("repeat");
        for f in 0..frames {
            let sz = (w.min(h) / 4).max(2);
            let x0 = (f * (w - sz)) / frames.max(1);
            let img = RgbaImage::from_fn(w, h, |x, y| {
                if x >= x0 && x < x0 + sz && y >= h / 3 && y < h / 3 + sz {
                    image::Rgba([230, 60, 40, 255])
                } else {
                    let t = (x * 255 / w.max(1)) as u8;
                    image::Rgba([t / 2, 80, 200 - t / 2, 255])
                }
            });
            enc.encode_frame(Frame::from_parts(
                img,
                0,
                0,
                Delay::from_numer_denom_ms(delay_ms, 1),
            ))
            .expect("gif frame");
        }
    }
    out
}

/// A named fixture.
pub struct Fixture {
    pub name: &'static str,
    pub bytes: Vec<u8>,
}

/// The standard benchmark and test set. Sizes are kept moderate so the whole
/// set runs in seconds. `big` adds a 4K PNG.
pub fn all(big: bool) -> Vec<Fixture> {
    let photo = photo_like(1024, 768, 11);
    let photo_small = photo_like(160, 120, 5);
    let ui = ui_graphic(1280, 720);
    let logo = transparent_logo(256, 256);
    let mut v = vec![
        Fixture {
            name: "photo-q92.jpg",
            bytes: encode_jpeg(&photo, 92),
        },
        Fixture {
            name: "photo-q75.jpg",
            bytes: encode_jpeg(&photo, 75),
        },
        Fixture {
            name: "photo-q40-small.jpg",
            bytes: encode_jpeg(&photo_small, 40),
        },
        Fixture {
            name: "portrait-exif6.jpg",
            bytes: with_exif_orientation(&encode_jpeg(&photo_like(240, 320, 3), 85), 6),
        },
        Fixture {
            name: "ui.png",
            bytes: encode_png(&ui.clone().into()),
        },
        Fixture {
            name: "photo.png",
            bytes: encode_png(&photo.clone().into()),
        },
        Fixture {
            name: "logo-alpha.png",
            bytes: encode_png(&logo.into()),
        },
        Fixture {
            name: "anim.gif",
            bytes: animated_gif(200, 120, 12, 80),
        },
        Fixture {
            name: "photo-q80.webp",
            bytes: encode_webp_lossy(&photo, 80.0),
        },
        Fixture {
            name: "ui-q90.webp",
            bytes: encode_webp_lossy(&ui, 90.0),
        },
    ];
    if big {
        v.push(Fixture {
            name: "ui-4k.png",
            bytes: encode_png(&ui_graphic(3840, 2160).into()),
        });
    }
    v
}
