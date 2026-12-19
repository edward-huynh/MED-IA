//! Mean SSIM, 8x8 windows, stride 4: 80% luma, 20% chroma. See docs/policy.md.

use crate::raster::Raster;

/// Share of the score given to colour (Cb and Cr) agreement.
const CHROMA_WEIGHT: f64 = 0.2;
const C1: f64 = (0.01 * 255.0) * (0.01 * 255.0);
const C2: f64 = (0.03 * 255.0) * (0.03 * 255.0);

/// Quality score in 0..=1 between a reference and a candidate. Dimension
/// mismatch scores 0. If either image has transparency the alpha planes are
/// compared too and the lower score wins.
pub(crate) fn ssim(reference: &Raster, candidate: &Raster) -> f64 {
    if reference.w != candidate.w || reference.h != candidate.h {
        return 0.0;
    }
    if reference.rgba == candidate.rgba {
        return 1.0;
    }
    let (w, h) = (reference.w as usize, reference.h as usize);
    let luma = plane_ssim(&reference.luma(), &candidate.luma(), w, h);
    let (rcb, rcr) = reference.chroma();
    let (ccb, ccr) = candidate.chroma();
    let chroma = (plane_ssim(&rcb, &ccb, w, h) + plane_ssim(&rcr, &ccr, w, h)) / 2.0;
    let mut score = CHROMA_WEIGHT * chroma + (1.0 - CHROMA_WEIGHT) * luma;
    if reference.has_alpha() || candidate.has_alpha() {
        score = score.min(plane_ssim(&reference.alpha(), &candidate.alpha(), w, h));
    }
    score
}

fn positions(len: usize, win: usize) -> Vec<usize> {
    let mut v: Vec<usize> = (0..=len - win).step_by(4).collect();
    if *v.last().unwrap() != len - win {
        v.push(len - win);
    }
    v
}

fn plane_ssim(a: &[u8], b: &[u8], w: usize, h: usize) -> f64 {
    if w == 0 || h == 0 {
        return 1.0;
    }
    let (wx, wy) = (w.min(8), h.min(8));
    let n = (wx * wy) as f64;
    let xs = positions(w, wx);
    let ys = positions(h, wy);
    let mut total = 0.0;
    for &y0 in &ys {
        for &x0 in &xs {
            let (mut sa, mut sb, mut saa, mut sbb, mut sab) = (0u32, 0u32, 0u32, 0u32, 0u32);
            for y in y0..y0 + wy {
                let row = y * w + x0;
                for i in row..row + wx {
                    let (p, q) = (u32::from(a[i]), u32::from(b[i]));
                    sa += p;
                    sb += q;
                    saa += p * p;
                    sbb += q * q;
                    sab += p * q;
                }
            }
            let (ma, mb) = (f64::from(sa) / n, f64::from(sb) / n);
            let va = f64::from(saa) / n - ma * ma;
            let vb = f64::from(sbb) / n - mb * mb;
            let cov = f64::from(sab) / n - ma * mb;
            total += ((2.0 * ma * mb + C1) * (2.0 * cov + C2))
                / ((ma * ma + mb * mb + C1) * (va + vb + C2));
        }
    }
    total / (xs.len() * ys.len()) as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient(w: u32, h: u32) -> Raster {
        let mut rgba = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let v = ((x * 3 + y * 2) % 256) as u8;
                rgba.extend_from_slice(&[v, v / 2, 255 - v, 255]);
            }
        }
        Raster { w, h, rgba }
    }

    #[test]
    fn identical_is_one() {
        let a = gradient(40, 30);
        assert_eq!(ssim(&a, &a.clone()), 1.0);
    }

    #[test]
    fn noise_lowers_score_monotonically() {
        let a = gradient(64, 64);
        let mut small = a.clone();
        let mut big = a.clone();
        for (i, p) in small.rgba.chunks_exact_mut(4).enumerate() {
            p[0] = p[0].saturating_add((i % 3) as u8);
        }
        for (i, p) in big.rgba.chunks_exact_mut(4).enumerate() {
            p[0] = p[0].saturating_add((i % 40) as u8);
            p[1] = p[1].saturating_sub((i % 37) as u8);
        }
        let (s, b) = (ssim(&a, &small), ssim(&a, &big));
        assert!(s < 1.0 && s > b && b > 0.0, "{s} {b}");
    }

    #[test]
    fn size_mismatch_is_zero_and_tiny_images_work() {
        assert_eq!(ssim(&gradient(8, 8), &gradient(9, 8)), 0.0);
        let a = gradient(3, 2);
        assert_eq!(ssim(&a, &a.clone()), 1.0);
    }

    #[test]
    fn alpha_difference_is_detected() {
        let a = gradient(32, 32);
        let mut b = a.clone();
        for p in b.rgba.chunks_exact_mut(4) {
            p[3] = 0;
        }
        assert!(ssim(&a, &b) < 0.5);
    }
}
