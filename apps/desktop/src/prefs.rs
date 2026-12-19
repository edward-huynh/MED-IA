//! Look-and-feel preferences. Kept apart from `config.toml`: those are
//! settings for the compressor and the command line rejects keys it does not
//! know, while these only matter to this window.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const MODES: [(&str, &str); 3] = [("system", "System"), ("light", "Light"), ("dark", "Dark")];

/// name, label, hue 0..1, saturation 0..1, lightness 0..1 (light mode).
/// `ink` is the theme's own neutral accent and carries no colour of its own.
pub const ACCENTS: [(&str, &str, f32, f32, f32); 5] = [
    ("ink", "Ink", 0.0, 0.0, 0.0),
    ("blue", "Blue", 0.60, 0.90, 0.52),
    ("violet", "Violet", 0.73, 0.75, 0.58),
    ("green", "Green", 0.40, 0.65, 0.36),
    ("orange", "Orange", 0.07, 0.92, 0.50),
];

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct Prefs {
    pub mode: String,
    pub accent: String,
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            mode: "system".into(),
            accent: "blue".into(),
        }
    }
}

impl Prefs {
    /// Replace anything unknown with the default, so a hand-edited or newer
    /// file can never leave the window without a theme.
    fn sanitised(mut self) -> Prefs {
        let d = Prefs::default();
        if !MODES.iter().any(|(k, _)| *k == self.mode) {
            self.mode = d.mode;
        }
        if !ACCENTS.iter().any(|(k, ..)| *k == self.accent) {
            self.accent = d.accent;
        }
        self
    }

    pub fn path() -> Option<PathBuf> {
        let cfg = med_ia_config::Config::default_path()?;
        Some(cfg.with_file_name("app.toml"))
    }

    /// Load from `path`. A missing or unreadable file gives the defaults: the
    /// look of the window is never worth an error dialog.
    pub fn load(path: Option<&std::path::Path>) -> Prefs {
        let Some(path) = path else {
            return Prefs::default();
        };
        std::fs::read_to_string(path)
            .ok()
            .and_then(|t| toml::from_str::<Prefs>(&t).ok())
            .unwrap_or_default()
            .sanitised()
    }

    pub fn save(&self, path: Option<&std::path::Path>) -> Result<(), String> {
        let path = path.ok_or("no settings location")?;
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let body = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(
            path,
            format!("# med-ia desktop app look, not read by the command line.\n{body}"),
        )
        .map_err(|e| e.to_string())
    }

    pub fn accent_hsl(&self) -> Option<(f32, f32, f32)> {
        ACCENTS
            .iter()
            .find(|(k, ..)| *k == self.accent)
            .filter(|(k, ..)| *k != "ink")
            .map(|&(_, _, h, s, l)| (h, s, l))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("med-ia-prefs-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d.join("app.toml")
    }

    #[test]
    fn round_trips_and_defaults_when_missing() {
        let p = tmp("rt");
        assert_eq!(Prefs::load(Some(&p)), Prefs::default());
        let want = Prefs {
            mode: "dark".into(),
            accent: "violet".into(),
        };
        want.save(Some(&p)).unwrap();
        assert_eq!(Prefs::load(Some(&p)), want);
    }

    #[test]
    fn unknown_values_and_garbage_fall_back() {
        let p = tmp("bad");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, "mode = \"neon\"\naccent = \"plaid\"\n").unwrap();
        assert_eq!(Prefs::load(Some(&p)), Prefs::default());
        std::fs::write(&p, "mode = [").unwrap();
        assert_eq!(Prefs::load(Some(&p)), Prefs::default());
        std::fs::write(&p, "accent = \"green\"\n").unwrap();
        let loaded = Prefs::load(Some(&p));
        assert_eq!(
            (loaded.mode.as_str(), loaded.accent.as_str()),
            ("system", "green")
        );
    }

    #[test]
    fn it_lives_next_to_the_config_file_but_is_a_different_file() {
        if let (Some(a), Some(c)) = (Prefs::path(), med_ia_config::Config::default_path()) {
            assert_eq!(a.parent(), c.parent());
            assert_ne!(a, c);
        }
    }

    #[test]
    fn ink_has_no_accent_colour() {
        assert!(Prefs {
            accent: "ink".into(),
            ..Prefs::default()
        }
        .accent_hsl()
        .is_none());
        assert!(Prefs::default().accent_hsl().is_some());
    }
}
