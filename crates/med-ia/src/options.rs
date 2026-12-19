use std::str::FromStr;

use crate::error::{Error, Result};
use crate::format::Format;
use crate::level::Level;

/// Which format the result should have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Target {
    /// Keep the input format. Default.
    #[default]
    Keep,
    /// Always return this format. The result may be larger than the input;
    /// see [`Output::larger_than_input`].
    Format(Format),
    /// Try the sensible formats and return the smallest result, the input
    /// itself included. Animated images are only optimised in place.
    Smallest,
}

impl FromStr for Target {
    type Err = Error;

    fn from_str(s: &str) -> Result<Target> {
        match s.trim().to_ascii_lowercase().as_str() {
            "keep" | "same" => Ok(Target::Keep),
            "auto" | "smallest" => Ok(Target::Smallest),
            "jpeg" | "jpg" => Ok(Target::Format(Format::Jpeg)),
            "png" => Ok(Target::Format(Format::Png)),
            "gif" => Ok(Target::Format(Format::Gif)),
            "webp" => Ok(Target::Format(Format::Webp)),
            _ => Err(Error::InvalidType(s.to_string())),
        }
    }
}

/// A bounding box in pixels. An image is scaled down, keeping its aspect
/// ratio, until it fits. The box does not depend on orientation: 1920x1080
/// and 1080x1920 are the same box, so a portrait photo is not squeezed into a
/// landscape box. Images already inside the box are never enlarged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    /// Box width.
    pub width: u32,
    /// Box height.
    pub height: u32,
}

impl Size {
    /// 1280x720.
    pub const HD: Size = Size {
        width: 1280,
        height: 720,
    };
    /// 1920x1080.
    pub const FHD: Size = Size {
        width: 1920,
        height: 1080,
    };
    /// 2560x1440 (QHD). Not the 2048-pixel cinema "2K".
    pub const QHD: Size = Size {
        width: 2560,
        height: 1440,
    };
    /// 3840x2160.
    pub const UHD: Size = Size {
        width: 3840,
        height: 2160,
    };

    /// A custom box. Both sides must be at least 1.
    pub fn new(width: u32, height: u32) -> Result<Size> {
        if width == 0 || height == 0 {
            return Err(Error::InvalidSize(format!("{width}x{height}")));
        }
        Ok(Size { width, height })
    }
}

impl FromStr for Size {
    type Err = Error;

    fn from_str(s: &str) -> Result<Size> {
        let t = s.trim().to_ascii_lowercase();
        match t.as_str() {
            "hd" | "720p" => return Ok(Size::HD),
            "fhd" | "fullhd" | "1080p" => return Ok(Size::FHD),
            "2k" | "qhd" | "1440p" => return Ok(Size::QHD),
            "4k" | "uhd" | "2160p" => return Ok(Size::UHD),
            _ => {}
        }
        let (w, h) = t
            .split_once(['x', '\u{d7}'])
            .ok_or_else(|| Error::InvalidSize(s.to_string()))?;
        match (w.trim().parse::<u32>(), h.trim().parse::<u32>()) {
            (Ok(w), Ok(h)) => Size::new(w, h).map_err(|_| Error::InvalidSize(s.to_string())),
            _ => Err(Error::InvalidSize(s.to_string())),
        }
    }
}

/// Parse `#rrggbb` or `rrggbb`.
pub fn parse_color(s: &str) -> Result<[u8; 3]> {
    let hex = s.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.is_ascii() {
        return Err(Error::InvalidColor(s.to_string()));
    }
    let byte = |i: usize| {
        u8::from_str_radix(&hex[i..i + 2], 16).map_err(|_| Error::InvalidColor(s.to_string()))
    };
    Ok([byte(0)?, byte(2)?, byte(4)?])
}

/// Settings for [`crate::optimize`].
#[derive(Debug, Clone)]
pub struct Options {
    /// Compression strength. Default 30.
    pub level: Level,
    /// Never change a pixel: only lossless passes run. Cannot be combined with
    /// `max_size`, nor with a conversion to JPEG or GIF.
    pub lossless_only: bool,
    /// Drop EXIF, ICC profiles and text chunks. Orientation is applied to the
    /// pixels first, so the image still displays the same way. Also accepts
    /// that a non-sRGB profile is lost when the image is re-encoded.
    pub strip_metadata: bool,
    /// Return the input unchanged when no candidate is smaller. Applies when
    /// the format and size are kept. Turning this off is meant for tests.
    pub keep_if_larger: bool,
    /// Output format. Default: keep the input format.
    pub target: Target,
    /// Scale down to fit this box. Default: keep the size.
    pub max_size: Option<Size>,
    /// Colour that transparency is flattened onto when the output is JPEG.
    pub background: [u8; 3],
    /// Refuse inputs with more pixels than this (GIF: summed over frames).
    /// `None` disables the check.
    pub max_input_pixels: Option<u64>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            level: Level::DEFAULT,
            lossless_only: false,
            strip_metadata: false,
            keep_if_larger: true,
            target: Target::Keep,
            max_size: None,
            background: [255, 255, 255],
            max_input_pixels: Some(100_000_000),
        }
    }
}

/// Result of [`crate::optimize`].
#[derive(Debug, Clone)]
pub struct Output {
    /// The encoded image. Equal to the input when `changed` is false.
    pub bytes: Vec<u8>,
    /// Format of `bytes`.
    pub format: Format,
    /// Width in pixels of the result.
    pub width: u32,
    /// Height in pixels of the result.
    pub height: u32,
    /// False when the input was returned as is.
    pub changed: bool,
    /// Quality score of the result against the (resized) input, 1.0 when
    /// lossless.
    pub ssim: f64,
    /// True when `changed` and the result is not smaller than the input. Only
    /// possible when a format or size was requested explicitly.
    pub larger_than_input: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_types_case_insensitively() {
        assert_eq!(
            "PNG".parse::<Target>().unwrap(),
            Target::Format(Format::Png)
        );
        assert_eq!(
            "WebP".parse::<Target>().unwrap(),
            Target::Format(Format::Webp)
        );
        assert_eq!(
            "jpg".parse::<Target>().unwrap(),
            Target::Format(Format::Jpeg)
        );
        assert_eq!("AUTO".parse::<Target>().unwrap(), Target::Smallest);
        assert!("bmp".parse::<Target>().is_err());
    }

    #[test]
    fn parses_sizes() {
        assert_eq!("fhd".parse::<Size>().unwrap(), Size::FHD);
        assert_eq!(
            "2K".parse::<Size>().unwrap(),
            Size {
                width: 2560,
                height: 1440
            }
        );
        assert_eq!("4k".parse::<Size>().unwrap(), Size::UHD);
        assert_eq!(
            "1000x500".parse::<Size>().unwrap(),
            Size {
                width: 1000,
                height: 500
            }
        );
        assert_eq!(
            "800X600".parse::<Size>().unwrap(),
            Size {
                width: 800,
                height: 600
            }
        );
        for bad in ["", "big", "0x10", "10x", "x10", "10x10x10", "-5x5"] {
            assert!(bad.parse::<Size>().is_err(), "{bad}");
        }
    }

    #[test]
    fn parses_colours() {
        assert_eq!(parse_color("#ff8000").unwrap(), [255, 128, 0]);
        assert_eq!(parse_color("000000").unwrap(), [0, 0, 0]);
        assert!(parse_color("#fff").is_err());
        assert!(parse_color("#gggggg").is_err());
    }
}
