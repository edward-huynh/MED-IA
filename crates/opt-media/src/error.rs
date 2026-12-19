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
    /// An encoder failed.
    #[error("encode failed: {0}")]
    Encode(String),
}

pub(crate) type Result<T> = std::result::Result<T, Error>;
