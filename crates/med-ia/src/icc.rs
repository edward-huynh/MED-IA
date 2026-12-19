//! Find an embedded ICC profile and decide whether dropping it is harmless.

use std::io::Cursor;

use crate::format::Format;

pub(crate) fn extract(bytes: &[u8], format: Format) -> Option<Vec<u8>> {
    match format {
        Format::Jpeg => jpeg(bytes),
        Format::Png => {
            let reader = png::Decoder::new(Cursor::new(bytes)).read_info().ok()?;
            reader.info().icc_profile.as_ref().map(|p| p.to_vec())
        }
        Format::Webp => webp(bytes),
        Format::Gif => None,
    }
}

fn jpeg(data: &[u8]) -> Option<Vec<u8>> {
    let mut parts: Vec<(u8, Vec<u8>)> = Vec::new();
    let mut i = 2;
    while i + 4 <= data.len() && data[i] == 0xFF {
        let marker = data[i + 1];
        if marker == 0xDA || marker == 0xD9 {
            break;
        }
        let len = usize::from(u16::from_be_bytes([data[i + 2], data[i + 3]]));
        let body = data.get(i + 4..i + 2 + len)?;
        if marker == 0xE2 && body.starts_with(b"ICC_PROFILE\0") && body.len() > 14 {
            parts.push((body[12], body[14..].to_vec()));
        }
        i += 2 + len;
    }
    if parts.is_empty() {
        return None;
    }
    parts.sort_by_key(|p| p.0);
    Some(parts.into_iter().flat_map(|p| p.1).collect())
}

fn webp(data: &[u8]) -> Option<Vec<u8>> {
    let mut i = 12;
    while i + 8 <= data.len() {
        let len = u32::from_le_bytes([data[i + 4], data[i + 5], data[i + 6], data[i + 7]]) as usize;
        if &data[i..i + 4] == b"ICCP" {
            return data.get(i + 8..i + 8 + len).map(<[u8]>::to_vec);
        }
        i += 8 + len + (len & 1);
    }
    None
}

/// Heuristic: an RGB profile that names itself sRGB. Display P3, Adobe RGB
/// and other wide-gamut profiles do not, and dropping them shifts colours.
pub(crate) fn is_srgb(profile: &[u8]) -> bool {
    profile.len() >= 128
        && &profile[16..20] == b"RGB "
        && profile[..profile.len().min(4096)]
            .windows(4)
            .any(|w| w == b"sRGB")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_srgb_by_name_and_space() {
        let mut p = vec![0u8; 200];
        p[16..20].copy_from_slice(b"RGB ");
        assert!(!is_srgb(&p));
        p[100..104].copy_from_slice(b"sRGB");
        assert!(is_srgb(&p));
        p[16..20].copy_from_slice(b"GRAY");
        assert!(!is_srgb(&p));
        assert!(!is_srgb(b"short"));
    }

    #[test]
    fn reassembles_split_jpeg_profiles_in_order() {
        let seg = |seq: u8, payload: &[u8]| {
            let mut body = b"ICC_PROFILE\0".to_vec();
            body.extend_from_slice(&[seq, 2]);
            body.extend_from_slice(payload);
            let mut s = vec![0xFF, 0xE2];
            s.extend_from_slice(&((body.len() + 2) as u16).to_be_bytes());
            s.extend_from_slice(&body);
            s
        };
        let mut j = vec![0xFF, 0xD8];
        j.extend(seg(2, b"world"));
        j.extend(seg(1, b"hello "));
        j.extend_from_slice(&[0xFF, 0xDA]);
        assert_eq!(extract(&j, Format::Jpeg).unwrap(), b"hello world");
        assert_eq!(extract(&[0xFF, 0xD8, 0xFF, 0xDA], Format::Jpeg), None);
    }
}
