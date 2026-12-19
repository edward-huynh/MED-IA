use std::io::Cursor;

use image::{ImageDecoder, ImageReader};

use crate::error::{Error, Result};
use crate::raster::Raster;

/// Decode any supported format to RGBA with the EXIF orientation applied.
/// Also returns the EXIF orientation number (1 when absent).
pub(crate) fn decode(bytes: &[u8]) -> Result<(Raster, u8)> {
    let reader = ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|e| Error::Decode(e.to_string()))?;
    let mut decoder = reader
        .into_decoder()
        .map_err(|e| Error::Decode(e.to_string()))?;
    let orientation = decoder
        .orientation()
        .map_err(|e| Error::Decode(e.to_string()))?;
    let mut img =
        image::DynamicImage::from_decoder(decoder).map_err(|e| Error::Decode(e.to_string()))?;
    img.apply_orientation(orientation);
    let rgba = img.into_rgba8();
    let (w, h) = rgba.dimensions();
    Ok((
        Raster {
            w,
            h,
            rgba: rgba.into_raw(),
        },
        orientation.to_exif(),
    ))
}
