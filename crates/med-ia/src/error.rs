/// Errors returned by this crate.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The bytes are not a JPEG, PNG, GIF or WebP file.
    #[error("unsupported or unrecognised image format")]
    UnsupportedFormat,
    /// The level is outside 5..=100.
    #[error("level must be in 5..=100, got {0}")]
    InvalidLevel(u8),
    /// The input could not be decoded.
    #[error("decode failed: {0}")]
    Decode(String),
    /// The requested combination of options cannot be honoured.
    #[error("unsupported operation: {0}")]
    Unsupported(String),
    /// The input has more pixels than `Options::max_input_pixels` allows.
    #[error("image has {pixels} pixels, the limit is {limit}")]
    TooLarge {
        /// Pixels in the input (for GIF, summed over frames).
        pixels: u64,
        /// The configured limit.
        limit: u64,
    },
    /// Re-encoding would drop a non-sRGB colour profile and change colours.
    #[error("the image has a non-sRGB colour profile that would be lost; set strip_metadata to accept the colour shift")]
    ColorProfile,
    /// A size string could not be parsed.
    #[error("invalid size {0:?}: use hd, fhd, 2k, 4k or WIDTHxHEIGHT")]
    InvalidSize(String),
    /// An image type string could not be parsed.
    #[error("invalid image type {0:?}: use jpeg, png, webp, gif or auto")]
    InvalidType(String),
    /// A colour string could not be parsed.
    #[error("invalid colour {0:?}: use #rrggbb")]
    InvalidColor(String),
    /// An encoder failed.
    #[error("encode failed: {0}")]
    Encode(String),
}

pub(crate) type Result<T> = std::result::Result<T, Error>;
