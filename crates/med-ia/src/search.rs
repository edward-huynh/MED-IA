/// A candidate encoding and its quality score.
pub(crate) struct Candidate {
    pub bytes: Vec<u8>,
    pub ssim: f64,
}

/// Find the smallest-parameter candidate that still reaches `target`.
///
/// `params` must be ordered from lowest to highest quality, and quality is
/// assumed to rise with the index. `eval` encodes one parameter and scores it.
/// Returns `None` if even the highest parameter misses the target.
pub(crate) fn lowest_passing<P: Copy>(
    params: &[P],
    target: f64,
    mut eval: impl FnMut(P) -> Option<Candidate>,
) -> Option<Candidate> {
    let (mut lo, mut hi) = (0usize, params.len());
    let mut best: Option<Candidate> = None;
    while lo < hi {
        let mid = (lo + hi) / 2;
        match eval(params[mid]) {
            Some(c) if c.ssim >= target => {
                best = Some(c);
                hi = mid;
            }
            _ => lo = mid + 1,
        }
    }
    best
}

/// Like [`lowest_passing`], but when nothing reaches the target the highest
/// parameter is returned anyway. For callers that must produce a result.
pub(crate) fn lowest_passing_or_max<P: Copy>(
    params: &[P],
    target: f64,
    mut eval: impl FnMut(P) -> Option<Candidate>,
) -> Option<Candidate> {
    lowest_passing(params, target, &mut eval).or_else(|| params.last().and_then(|&p| eval(p)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_boundary() {
        let params: Vec<u32> = (30..=95).collect();
        let got = lowest_passing(&params, 0.9, |q| {
            Some(Candidate {
                bytes: vec![q as u8],
                ssim: f64::from(q) / 100.0,
            })
        })
        .unwrap();
        assert_eq!(got.bytes, vec![90]);
    }

    #[test]
    fn or_max_falls_back_to_the_best_parameter() {
        let params = [1u32, 2, 3];
        let got = lowest_passing_or_max(&params, 2.0, |p| {
            Some(Candidate {
                bytes: vec![p as u8],
                ssim: 0.5,
            })
        })
        .unwrap();
        assert_eq!(got.bytes, vec![3]);
    }

    #[test]
    fn none_when_unreachable() {
        let params = [1u32, 2, 3];
        assert!(lowest_passing(&params, 2.0, |_| Some(Candidate {
            bytes: vec![],
            ssim: 1.0
        }))
        .is_none());
    }
}
