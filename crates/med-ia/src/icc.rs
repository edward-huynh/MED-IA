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

/// sRGB colorants as written in an ICC v2/v4 profile (D50-adapted XYZ).
const SRGB_COLORANTS: [[f64; 3]; 3] = [
    [0.4361, 0.2225, 0.0139],
    [0.3851, 0.7169, 0.0971],
    [0.1431, 0.0606, 0.7141],
];

fn be32(p: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(p.get(at..at + 4)?.try_into().ok()?))
}

fn s15(p: &[u8], at: usize) -> Option<f64> {
    Some(f64::from(be32(p, at)? as i32) / 65536.0)
}

fn tag<'a>(p: &'a [u8], sig: &[u8; 4]) -> Option<&'a [u8]> {
    let n = be32(p, 128)? as usize;
    for k in 0..n.min(200) {
        let e = 132 + 12 * k;
        if p.get(e..e + 4)? == sig {
            let (off, size) = (be32(p, e + 4)? as usize, be32(p, e + 8)? as usize);
            return p.get(off..off.checked_add(size)?);
        }
    }
    None
}

fn colorant(p: &[u8], sig: &[u8; 4]) -> Option<[f64; 3]> {
    let t = tag(p, sig)?;
    (t.get(..4)? == b"XYZ ").then_some(())?;
    Some([s15(t, 8)?, s15(t, 12)?, s15(t, 16)?])
}

/// Tone curve evaluated at 0.5. sRGB gives 0.214, a pure 2.2 gamma 0.218.
fn curve_at_half(t: &[u8]) -> Option<f64> {
    let x = 0.5f64;
    match t.get(..4)? {
        b"curv" => {
            let n = be32(t, 8)? as usize;
            match n {
                0 => Some(x),
                1 => {
                    Some(x.powf(f64::from(u16::from_be_bytes([*t.get(12)?, *t.get(13)?])) / 256.0))
                }
                _ => {
                    let pos = x * (n - 1) as f64;
                    let (i, f) = (pos.floor() as usize, pos.fract());
                    let at = |i: usize| -> Option<f64> {
                        let b = t.get(12 + 2 * i..14 + 2 * i)?;
                        Some(f64::from(u16::from_be_bytes([b[0], b[1]])) / 65535.0)
                    };
                    Some(at(i)? * (1.0 - f) + at((i + 1).min(n - 1))? * f)
                }
            }
        }
        b"para" => {
            let kind = u16::from_be_bytes([*t.get(8)?, *t.get(9)?]);
            let p = |i: usize| s15(t, 12 + 4 * i);
            let g = p(0)?;
            Some(match kind {
                0 => x.powf(g),
                1 => {
                    let (a, b) = (p(1)?, p(2)?);
                    if x >= -b / a {
                        (a * x + b).powf(g)
                    } else {
                        0.0
                    }
                }
                2 => {
                    let (a, b, c) = (p(1)?, p(2)?, p(3)?);
                    if x >= -b / a {
                        (a * x + b).powf(g) + c
                    } else {
                        c
                    }
                }
                3 => {
                    let (a, b, c, d) = (p(1)?, p(2)?, p(3)?, p(4)?);
                    if x >= d {
                        (a * x + b).powf(g)
                    } else {
                        c * x
                    }
                }
                4 => {
                    let (a, b, c, d, e, f) = (p(1)?, p(2)?, p(3)?, p(4)?, p(5)?, p(6)?);
                    if x >= d {
                        (a * x + b).powf(g) + e
                    } else {
                        c * x + f
                    }
                }
                _ => return None,
            })
        }
        _ => None,
    }
}

/// True for an RGB display profile whose colorants are sRGB's and whose tone
/// curves are sRGB-like (gamma about 2.2), however it is named: many tools
/// write compact profiles with no "sRGB" in the description. Anything else
/// (Display P3, Adobe RGB, linear or unusual curves, unparsable) is false.
/// Dropping an sRGB profile changes nothing visible; dropping another shifts
/// colours.
pub(crate) fn is_srgb(profile: &[u8]) -> bool {
    if profile.len() < 132 || &profile[16..20] != b"RGB " {
        return false;
    }
    let primaries_match =
        [b"rXYZ", b"gXYZ", b"bXYZ"]
            .iter()
            .zip(SRGB_COLORANTS)
            .all(|(sig, want)| {
                colorant(profile, sig)
                    .is_some_and(|got| got.iter().zip(want).all(|(g, w)| (g - w).abs() < 0.003))
            });
    let curves_match = [b"rTRC", b"gTRC", b"bTRC"].iter().all(|sig| {
        tag(profile, sig)
            .and_then(curve_at_half)
            .is_some_and(|v| (0.19..=0.24).contains(&v))
    });
    primaries_match && curves_match
}

/// True when dropping the embedded profile (if any) would change colours.
pub(crate) fn would_shift_colours(bytes: &[u8], format: Format) -> bool {
    extract(bytes, format).is_some_and(|p| !is_srgb(&p))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal RGB profile with the given colorants and a gamma curve.
    fn profile(colorants: [[f64; 3]; 3], curve: Vec<u8>) -> Vec<u8> {
        let fixed = |v: f64| ((v * 65536.0).round() as i32).to_be_bytes();
        let mut data: Vec<(&[u8; 4], Vec<u8>)> = Vec::new();
        for (sig, c) in [b"rXYZ", b"gXYZ", b"bXYZ"].into_iter().zip(colorants) {
            let mut t = b"XYZ \0\0\0\0".to_vec();
            for v in c {
                t.extend_from_slice(&fixed(v));
            }
            data.push((sig, t));
        }
        for sig in [b"rTRC", b"gTRC", b"bTRC"] {
            data.push((sig, curve.clone()));
        }
        let mut p = vec![0u8; 128];
        p[16..20].copy_from_slice(b"RGB ");
        p.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut off = 132 + 12 * data.len();
        let mut body = Vec::new();
        for (sig, t) in &data {
            p.extend_from_slice(*sig);
            p.extend_from_slice(&(off as u32).to_be_bytes());
            p.extend_from_slice(&(t.len() as u32).to_be_bytes());
            off += t.len();
            body.extend_from_slice(t);
        }
        p.extend_from_slice(&body);
        p
    }

    fn gamma_curve(gamma: f64) -> Vec<u8> {
        let mut t = b"curv\0\0\0\0".to_vec();
        t.extend_from_slice(&1u32.to_be_bytes());
        t.extend_from_slice(&((gamma * 256.0).round() as u16).to_be_bytes());
        t.extend_from_slice(&[0, 0]);
        t
    }

    /// The parametric curve type 3 that sRGB profiles use.
    fn srgb_parametric() -> Vec<u8> {
        let fixed = |v: f64| ((v * 65536.0).round() as i32).to_be_bytes();
        let mut t = b"para\0\0\0\0".to_vec();
        t.extend_from_slice(&3u16.to_be_bytes());
        t.extend_from_slice(&[0, 0]);
        for v in [2.4, 1.0 / 1.055, 0.055 / 1.055, 1.0 / 12.92, 0.04045] {
            t.extend_from_slice(&fixed(v));
        }
        t
    }

    #[test]
    fn recognises_srgb_by_colorants_and_curve_not_by_name() {
        assert!(is_srgb(&profile(SRGB_COLORANTS, gamma_curve(2.2))));
        assert!(is_srgb(&profile(SRGB_COLORANTS, srgb_parametric())));
    }

    #[test]
    fn wide_gamut_linear_and_broken_profiles_are_not_srgb() {
        let p3 = [
            [0.5151, 0.2412, -0.0011],
            [0.2920, 0.6922, 0.0419],
            [0.1571, 0.0666, 0.7841],
        ];
        assert!(
            !is_srgb(&profile(p3, gamma_curve(2.2))),
            "Display P3 primaries"
        );
        assert!(
            !is_srgb(&profile(SRGB_COLORANTS, gamma_curve(1.0))),
            "linear curve"
        );
        assert!(
            !is_srgb(&profile(SRGB_COLORANTS, gamma_curve(1.8))),
            "gamma 1.8"
        );
        assert!(
            !is_srgb(&profile(SRGB_COLORANTS, gamma_curve(2.0))),
            "gamma 2.0"
        );
        assert!(!is_srgb(b"short"));
        let mut gray = profile(SRGB_COLORANTS, gamma_curve(2.2));
        gray[16..20].copy_from_slice(b"GRAY");
        assert!(!is_srgb(&gray));
        let mut truncated = profile(SRGB_COLORANTS, gamma_curve(2.2));
        truncated.truncate(200);
        assert!(!is_srgb(&truncated));
    }

    #[test]
    fn a_jpeg_with_a_compact_srgb_profile_does_not_shift_colours() {
        let wrap = |profile: &[u8]| {
            let mut body = b"ICC_PROFILE\0\x01\x01".to_vec();
            body.extend_from_slice(profile);
            let mut j = vec![0xFF, 0xD8, 0xFF, 0xE2];
            j.extend_from_slice(&((body.len() + 2) as u16).to_be_bytes());
            j.extend_from_slice(&body);
            j.extend_from_slice(&[0xFF, 0xDA]);
            j
        };
        let srgb = wrap(&profile(SRGB_COLORANTS, srgb_parametric()));
        assert!(!would_shift_colours(&srgb, Format::Jpeg));
        let p3 = [
            [0.5151, 0.2412, -0.0011],
            [0.2920, 0.6922, 0.0419],
            [0.1571, 0.0666, 0.7841],
        ];
        assert!(would_shift_colours(
            &wrap(&profile(p3, srgb_parametric())),
            Format::Jpeg
        ));
        assert!(
            !would_shift_colours(&[0xFF, 0xD8, 0xFF, 0xDA], Format::Jpeg),
            "no profile"
        );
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
