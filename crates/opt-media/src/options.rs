use crate::format::Format;
use crate::level::Level;

/// Settings for [`crate::optimize`].
#[derive(Debug, Clone)]
pub struct Options {
    /// Compression strength. Default 30.
    pub level: Level,
    /// Never change a pixel: only lossless passes run.
    pub lossless_only: bool,
    /// Drop EXIF, ICC profiles and text chunks. Orientation is applied to the
    /// pixels first, so the image still displays the same way.
    pub strip_metadata: bool,
    /// Return the input unchanged when no candidate is smaller. Turning this
    /// off is meant for tests and benchmarks.
    pub keep_if_larger: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            level: Level::DEFAULT,
            lossless_only: false,
            strip_metadata: false,
            keep_if_larger: true,
        }
    }
}

/// Result of [`crate::optimize`].
#[derive(Debug, Clone)]
pub struct Output {
    /// The encoded image. Equal to the input when `changed` is false.
    pub bytes: Vec<u8>,
    /// Format of `bytes`, always the input format.
    pub format: Format,
    /// Width in pixels, after EXIF orientation.
    pub width: u32,
    /// Height in pixels, after EXIF orientation.
    pub height: u32,
    /// False when the input was returned as is.
    pub changed: bool,
    /// Quality score of the result against the input, 1.0 when lossless.
    pub ssim: f64,
}
