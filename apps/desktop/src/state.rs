//! Everything the app does that is not drawing: the editable copy of the
//! settings, validation, and the "try it on a file" run. No GPUI in here, so it
//! is tested without a window.

use std::path::{Path, PathBuf};
use std::time::Instant;

use med_ia_config::Config;

/// Values for the type drop-down. `keep` means the key is left out of the file.
pub const TYPES: [(&str, &str); 6] = [
    ("keep", "Keep the input format"),
    ("auto", "Smallest of the candidates"),
    ("webp", "WebP"),
    ("jpeg", "JPEG"),
    ("png", "PNG"),
    ("gif", "GIF"),
];

/// Values for the size drop-down. `none` means the key is left out.
pub const SIZES: [(&str, &str); 6] = [
    ("none", "Keep the size"),
    ("hd", "HD, fit 1280 x 720"),
    ("fhd", "Full HD, fit 1920 x 1080"),
    ("2k", "2K, fit 2560 x 1440"),
    ("4k", "4K, fit 3840 x 2160"),
    ("custom", "Custom box"),
];

/// The settings as the form edits them: every field has a value.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    pub level: u8,
    pub lossless_only: bool,
    pub strip_metadata: bool,
    pub target: String,
    pub size: String,
    pub custom_size: String,
    pub background: String,
}

impl Default for Draft {
    fn default() -> Self {
        Draft {
            level: med_ia::Level::DEFAULT.get(),
            lossless_only: false,
            strip_metadata: false,
            target: "keep".into(),
            size: "none".into(),
            custom_size: "1600x900".into(),
            background: "#ffffff".into(),
        }
    }
}

impl Draft {
    pub fn from_config(c: &Config) -> Draft {
        let d = Draft::default();
        let (size, custom_size) = match c.size.as_deref() {
            None => ("none".to_string(), d.custom_size.clone()),
            Some(s)
                if SIZES.iter().any(|(k, _)| {
                    *k == s.to_ascii_lowercase() && *k != "custom" && *k != "none"
                }) =>
            {
                (s.to_ascii_lowercase(), d.custom_size.clone())
            }
            Some(s) => ("custom".to_string(), s.to_string()),
        };
        Draft {
            level: c.level.unwrap_or(d.level),
            lossless_only: c.lossless_only.unwrap_or(false),
            strip_metadata: c.strip_metadata.unwrap_or(false),
            target: c
                .target
                .clone()
                .map(|t| t.to_ascii_lowercase())
                .unwrap_or(d.target),
            size,
            custom_size,
            background: c.background.clone().unwrap_or(d.background),
        }
    }

    pub fn to_config(&self) -> Config {
        Config {
            level: Some(self.level),
            lossless_only: Some(self.lossless_only),
            strip_metadata: Some(self.strip_metadata),
            target: (self.target != "keep").then(|| self.target.clone()),
            size: match self.size.as_str() {
                "none" => None,
                "custom" => Some(self.custom_size.trim().to_string()),
                preset => Some(preset.to_string()),
            },
            background: Some(self.background.trim().to_string()),
        }
    }

    /// The first thing wrong with these values, if anything.
    pub fn problem(&self) -> Option<String> {
        self.to_config().validate().err()
    }

    /// One line describing what the level means, for the form.
    pub fn level_summary(&self) -> String {
        match med_ia::Level::new(self.level) {
            Ok(l) => format!(
                "Lossy results must score at least SSIM {:.3}. Palette results (PNG, GIF) must also keep every 64x64 block within a colour error of {:.1}.",
                l.target_ssim(),
                l.max_palette_chroma_error()
            ),
            Err(e) => e.to_string(),
        }
    }
}

/// The form's working state: what is on screen, what is on disk, and the last
/// message. Separate from the drawing code so it can be tested.
pub struct Session {
    pub config_path: Option<PathBuf>,
    pub saved: Draft,
    pub draft: Draft,
    /// (is_error, text) shown in the header.
    pub message: Option<(bool, String)>,
}

impl Session {
    /// Load the settings at `path`. A file that cannot be read gives the
    /// defaults and an error message, so the app still opens.
    pub fn open(path: Option<PathBuf>) -> Session {
        let loaded = match &path {
            Some(p) if p.exists() => Config::load(Some(p)),
            _ => Ok(Config::default()),
        };
        let (draft, message) = match loaded {
            Ok(c) => (Draft::from_config(&c), None),
            Err(e) => (
                Draft::default(),
                Some((
                    true,
                    format!("Could not read the settings file, showing defaults. {e}"),
                )),
            ),
        };
        Session {
            config_path: path,
            saved: draft.clone(),
            draft,
            message,
        }
    }

    pub fn dirty(&self) -> bool {
        self.draft != self.saved
    }

    pub fn save(&mut self) {
        let Some(path) = self.config_path.clone() else {
            self.message = Some((true, "No home directory, nowhere to save.".into()));
            return;
        };
        match self.draft.to_config().save(&path) {
            Ok(()) => {
                self.saved = self.draft.clone();
                self.message = Some((false, format!("Saved to {}", path.display())));
            }
            Err(e) => self.message = Some((true, e)),
        }
    }

    pub fn revert(&mut self) {
        self.draft = self.saved.clone();
        self.message = None;
    }

    pub fn defaults(&mut self) {
        self.draft = Draft::default();
        self.message = None;
    }
}

/// What "try it" reports.
#[derive(Debug, Clone, PartialEq)]
pub struct TryResult {
    pub file: String,
    pub in_bytes: usize,
    pub out_bytes: usize,
    pub format: String,
    pub width: u32,
    pub height: u32,
    pub ssim: f64,
    pub changed: bool,
    pub larger_than_input: bool,
    pub millis: u128,
    /// The optimised bytes, kept so the user can save them.
    pub data: Vec<u8>,
}

impl TryResult {
    pub fn saved_percent(&self) -> f64 {
        if self.in_bytes == 0 {
            0.0
        } else {
            100.0 * (1.0 - self.out_bytes as f64 / self.in_bytes as f64)
        }
    }

    pub fn describe(&self) -> String {
        let kb = |n: usize| format!("{:.1} KB", n as f64 / 1024.0);
        let state = if !self.changed {
            "nothing smaller was found, file left as it was".to_string()
        } else if self.larger_than_input {
            "larger than the input, as the settings ask for a format or size".to_string()
        } else {
            format!("{:.1}% smaller", self.saved_percent())
        };
        format!(
            "{}: {} to {} ({state}). {} {}x{}, quality score {:.4}, {} ms.",
            self.file,
            kb(self.in_bytes),
            kb(self.out_bytes),
            self.format.to_uppercase(),
            self.width,
            self.height,
            self.ssim,
            self.millis
        )
    }
}

/// Run the library on one file with these settings. Pure and blocking: call it
/// off the UI thread.
pub fn try_file(path: &Path, config: &Config) -> Result<TryResult, String> {
    let opts = config.options()?;
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let start = Instant::now();
    let out = med_ia::optimize(&bytes, &opts).map_err(|e| e.to_string())?;
    Ok(TryResult {
        file: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        in_bytes: bytes.len(),
        out_bytes: out.bytes.len(),
        format: out.format.extension().to_string(),
        width: out.width,
        height: out.height,
        ssim: out.ssim,
        changed: out.changed,
        larger_than_input: out.larger_than_input,
        millis: start.elapsed().as_millis(),
        data: out.bytes,
    })
}

/// Where a result would be written when the user saves it: next to the source
/// with the new extension, never over the source.
pub fn suggested_output(source: &Path, format: &str) -> PathBuf {
    let stem = source
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "image".into());
    let name = format!("{stem}.optimised.{format}");
    source.with_file_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use med_ia_fixtures as fx;

    fn tmp_path(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("med-ia-app-session-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d.join("med-ia").join("config.toml")
    }

    #[test]
    fn a_session_saves_reverts_and_resets() {
        let path = tmp_path("flow");
        let mut s = Session::open(Some(path.clone()));
        assert!(
            !s.dirty() && s.message.is_none(),
            "a missing file is not an error"
        );

        s.draft.level = 60;
        s.draft.target = "webp".into();
        s.draft.size = "fhd".into();
        assert!(s.dirty());
        s.save();
        assert!(!s.dirty());
        assert!(matches!(&s.message, Some((false, m)) if m.starts_with("Saved to")));

        // What was written is what the command line will read back.
        let on_disk = Config::load(Some(&path)).unwrap();
        assert_eq!(
            (
                on_disk.level,
                on_disk.target.as_deref(),
                on_disk.size.as_deref()
            ),
            (Some(60), Some("webp"), Some("fhd"))
        );
        let reopened = Session::open(Some(path.clone()));
        assert_eq!(reopened.draft, s.draft);

        s.draft.level = 10;
        assert!(s.dirty());
        s.revert();
        assert_eq!(s.draft.level, 60);
        assert!(!s.dirty());

        s.defaults();
        assert_eq!(s.draft, Draft::default());
        assert!(s.dirty(), "defaults differ from what is saved until saved");
    }

    #[test]
    fn an_invalid_draft_is_not_written() {
        let path = tmp_path("invalid");
        let mut s = Session::open(Some(path.clone()));
        s.draft.level = 1;
        s.save();
        assert!(matches!(&s.message, Some((true, _))));
        assert!(s.dirty() && !path.exists());
    }

    #[test]
    fn a_broken_file_opens_as_defaults_with_a_warning_and_is_not_overwritten_by_opening() {
        let path = tmp_path("broken");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "bogus = 1\n").unwrap();
        let s = Session::open(Some(path.clone()));
        assert_eq!(s.draft, Draft::default());
        assert!(matches!(&s.message, Some((true, m)) if m.contains("Could not read")));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "bogus = 1\n");
        assert!(Session::open(None).config_path.is_none());
    }

    #[test]
    fn defaults_round_trip_through_a_config() {
        let d = Draft::default();
        assert_eq!(Draft::from_config(&d.to_config()), d);
        let c = d.to_config();
        assert_eq!(c.target, None);
        assert_eq!(c.size, None);
        assert_eq!(c.level, Some(30));
        assert!(d.problem().is_none());
    }

    #[test]
    fn presets_and_custom_sizes_are_told_apart() {
        for (preset, _) in SIZES.iter().filter(|(k, _)| *k != "none" && *k != "custom") {
            let c = Config {
                size: Some(preset.to_string()),
                ..Config::default()
            };
            let d = Draft::from_config(&c);
            assert_eq!(d.size, *preset);
            assert_eq!(d.to_config().size.as_deref(), Some(*preset));
        }
        let c = Config {
            size: Some("1000x500".into()),
            ..Config::default()
        };
        let d = Draft::from_config(&c);
        assert_eq!(
            (d.size.as_str(), d.custom_size.as_str()),
            ("custom", "1000x500")
        );
        assert_eq!(d.to_config().size.as_deref(), Some("1000x500"));
        let upper = Config {
            size: Some("FHD".into()),
            ..Config::default()
        };
        assert_eq!(Draft::from_config(&upper).size, "fhd");
    }

    #[test]
    fn problems_are_reported_in_words() {
        let bad_level = Draft {
            level: 2,
            ..Draft::default()
        };
        assert!(bad_level.problem().unwrap().contains("level"));
        let bad_size = Draft {
            size: "custom".into(),
            custom_size: "wide".into(),
            ..Draft::default()
        };
        assert!(bad_size.problem().unwrap().contains("size"));
        let bad_colour = Draft {
            background: "red".into(),
            ..Draft::default()
        };
        assert!(bad_colour.problem().unwrap().contains("colour"));
        let clash = Draft {
            lossless_only: true,
            size: "hd".into(),
            ..Draft::default()
        };
        assert!(clash.problem().unwrap().contains("lossless_only"));
    }

    #[test]
    fn level_summary_follows_the_level() {
        let low = Draft {
            level: 5,
            ..Draft::default()
        }
        .level_summary();
        let high = Draft {
            level: 100,
            ..Draft::default()
        }
        .level_summary();
        assert!(
            low.contains("0.995") && high.contains("0.900"),
            "{low} / {high}"
        );
    }

    #[test]
    fn try_file_applies_the_settings() {
        let dir = std::env::temp_dir().join(format!("med-ia-app-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("photo.jpg");
        std::fs::write(&src, fx::encode_jpeg(&fx::photo_like(1200, 800, 3), 92)).unwrap();

        let keep = try_file(&src, &Draft::default().to_config()).unwrap();
        assert!(keep.changed && keep.out_bytes < keep.in_bytes && keep.format == "jpg");

        let converted = Draft {
            target: "webp".into(),
            size: "hd".into(),
            ..Draft::default()
        };
        let r = try_file(&src, &converted.to_config()).unwrap();
        assert_eq!(r.format, "webp");
        assert_eq!((r.width, r.height), (1080, 720));
        assert!(r.describe().contains("photo.jpg") && r.describe().contains("WEBP"));
        assert_eq!(
            suggested_output(&src, &r.format),
            dir.join("photo.optimised.webp")
        );

        assert!(try_file(&dir.join("missing.png"), &Config::default()).is_err());
        let invalid = Draft {
            level: 1,
            ..Draft::default()
        };
        assert!(try_file(&src, &invalid.to_config()).is_err());
    }
}
