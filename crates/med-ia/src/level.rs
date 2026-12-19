use crate::error::{Error, Result};

/// Compression strength, 5 (gentlest) to 100 (strongest).
///
/// A level is turned into a minimum quality score (SSIM) that every lossy
/// result must reach. See `docs/policy.md`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Level(u8);

/// (level, target SSIM) anchors. Values between anchors are interpolated.
/// Starting values, see the calibration log in docs/policy.md.
const ANCHORS: [(u8, f64); 4] = [(5, 0.995), (30, 0.980), (60, 0.955), (100, 0.900)];

impl Level {
    /// Lowest level.
    pub const MIN: u8 = 5;
    /// Highest level.
    pub const MAX: u8 = 100;
    /// Default level.
    pub const DEFAULT: Level = Level(30);

    /// Create a level, rejecting values outside 5..=100.
    pub fn new(value: u8) -> Result<Level> {
        if (Self::MIN..=Self::MAX).contains(&value) {
            Ok(Level(value))
        } else {
            Err(Error::InvalidLevel(value))
        }
    }

    /// The numeric value.
    pub fn get(self) -> u8 {
        self.0
    }

    /// Minimum SSIM a lossy result must reach at this level.
    pub fn target_ssim(self) -> f64 {
        let l = f64::from(self.0);
        for pair in ANCHORS.windows(2) {
            let (l0, s0) = (f64::from(pair[0].0), pair[0].1);
            let (l1, s1) = (f64::from(pair[1].0), pair[1].1);
            if l <= l1 {
                return s0 + (s1 - s0) * (l - l0) / (l1 - l0);
            }
        }
        ANCHORS[ANCHORS.len() - 1].1
    }
}

impl Level {
    /// Largest block-wise colour error a palette result may have, in the
    /// units of [`crate::QualityStats::chroma_max`]. Palette codecs (PNG, GIF)
    /// can turn a smooth gradient into banded patches of a different hue while
    /// the whole-image SSIM stays high; transform codecs (JPEG, WebP) do not
    /// fail that way. Measured on five real PNGs at level 30: the two visibly
    /// damaged results scored 4.4 and 12.4 and the three good ones 1.9 or less;
    /// a limit of 3.2 still let a faint grey cast through on one of them, hence
    /// 2.1. Five images is thin evidence: treat the constants as provisional.
    pub fn max_palette_chroma_error(self) -> f64 {
        1.5 + f64::from(self.0) / 50.0
    }
}

impl Default for Level {
    fn default() -> Self {
        Level::DEFAULT
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_is_enforced() {
        assert!(Level::new(4).is_err());
        assert!(Level::new(5).is_ok());
        assert!(Level::new(100).is_ok());
        assert!(Level::new(101).is_err());
    }

    #[test]
    fn target_decreases_with_level() {
        let mut prev = f64::MAX;
        for v in 5..=100u8 {
            let t = Level::new(v).unwrap().target_ssim();
            assert!(t <= prev, "level {v}");
            prev = t;
        }
        assert!((Level::new(30).unwrap().target_ssim() - 0.98).abs() < 1e-12);
        assert!((Level::new(100).unwrap().target_ssim() - 0.90).abs() < 1e-12);
    }
}
