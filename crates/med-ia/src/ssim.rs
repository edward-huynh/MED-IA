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

/// Quality summary: the overall score plus how bad the worst regions are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QualityStats {
    /// Overall score, the one `optimize` targets.
    pub mean: f64,
    /// 5th percentile of the luma SSIM of 64x64-pixel blocks: how the worst
    /// twentieth of the image looks, so a mean that hides local damage shows up.
    pub block_p5: f64,
    /// Luma SSIM of the single worst 64x64 block.
    pub block_min: f64,
    /// Top-left pixel (x, y) of that worst block.
    pub worst_at: (u32, u32),
    /// 95th percentile, over 64x64 blocks, of the mean absolute error of the
    /// Cb and Cr planes (0 to 255 scale). Catches hue shifts that luma-based
    /// SSIM does not see, such as a palette turning skin tones grey.
    pub chroma_p95: f64,
    /// Same, for the single worst block.
    pub chroma_max: f64,
}

const BLOCK: usize = 64;

/// Same score as [`ssim`], plus statistics over 64x64 blocks of the luma plane.
pub(crate) fn ssim_stats(reference: &Raster, candidate: &Raster) -> QualityStats {
    let mean = ssim(reference, candidate);
    if reference.w != candidate.w || reference.h != candidate.h || reference.rgba == candidate.rgba
    {
        return QualityStats {
            mean,
            block_p5: mean,
            block_min: mean,
            worst_at: (0, 0),
            chroma_p95: 0.0,
            chroma_max: 0.0,
        };
    }
    let (w, h) = (reference.w as usize, reference.h as usize);
    let (a, b) = (reference.luma(), candidate.luma());
    let (wx, wy) = (w.min(8), h.min(8));
    let n = (wx * wy) as f64;
    let (bw, bh) = (w.div_ceil(BLOCK), h.div_ceil(BLOCK));
    let mut sum = vec![0.0f64; bw * bh];
    let mut cnt = vec![0u32; bw * bh];
    for &y0 in &positions(h, wy) {
        for &x0 in &positions(w, wx) {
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
            let v = ((2.0 * ma * mb + C1) * (2.0 * cov + C2))
                / ((ma * ma + mb * mb + C1) * (va + vb + C2));
            let k = (y0 / BLOCK) * bw + x0 / BLOCK;
            sum[k] += v;
            cnt[k] += 1;
        }
    }
    let scored: Vec<(usize, f64)> = sum
        .iter()
        .zip(&cnt)
        .enumerate()
        .filter(|(_, (_, &c))| c > 0)
        .map(|(i, (s, &c))| (i, s / f64::from(c)))
        .collect();
    let worst_at = scored
        .iter()
        .min_by(|x, y| x.1.total_cmp(&y.1))
        .map_or((0, 0), |&(i, _)| {
            ((i % bw * BLOCK) as u32, (i / bw * BLOCK) as u32)
        });
    let mut blocks: Vec<f64> = scored.iter().map(|b| b.1).collect();
    blocks.sort_by(|x, y| x.total_cmp(y));
    let block_min = blocks.first().copied().unwrap_or(mean);
    let block_p5 = blocks.get(blocks.len() * 5 / 100).copied().unwrap_or(mean);
    let (chroma_p95, chroma_max) = block_chroma_error(reference, candidate, bw, bh);
    QualityStats {
        mean,
        block_p5,
        block_min,
        worst_at,
        chroma_p95,
        chroma_max,
    }
}

fn block_chroma_error(a: &Raster, b: &Raster, bw: usize, bh: usize) -> (f64, f64) {
    let (w, h) = (a.w as usize, a.h as usize);
    let ((acb, acr), (bcb, bcr)) = (a.chroma(), b.chroma());
    let mut sum = vec![0u64; bw * bh];
    let mut cnt = vec![0u64; bw * bh];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let k = (y / BLOCK) * bw + x / BLOCK;
            sum[k] += u64::from(acb[i].abs_diff(bcb[i])) + u64::from(acr[i].abs_diff(bcr[i]));
            cnt[k] += 1;
        }
    }
    let mut errs: Vec<f64> = sum
        .iter()
        .zip(&cnt)
        .filter(|(_, &c)| c > 0)
        .map(|(&s, &c)| s as f64 / (2.0 * c as f64))
        .collect();
    errs.sort_by(|x, y| x.total_cmp(y));
    let max = errs.last().copied().unwrap_or(0.0);
    let p95 = errs
        .get((errs.len() * 95 / 100).min(errs.len().saturating_sub(1)))
        .copied()
        .unwrap_or(0.0);
    (p95, max)
}

/// Worst 64x64-block colour error (mean absolute Cb and Cr difference). Cheap
/// compared with the full statistics: no luma windows.
pub(crate) fn chroma_block_max(reference: &Raster, candidate: &Raster) -> f64 {
    if reference.w != candidate.w || reference.h != candidate.h {
        return f64::MAX;
    }
    let (w, h) = (reference.w as usize, reference.h as usize);
    block_chroma_error(reference, candidate, w.div_ceil(BLOCK), h.div_ceil(BLOCK)).1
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
