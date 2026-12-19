//! The settings file shared by the `med-ia` command line and the desktop app.
//!
//! Location: `$XDG_CONFIG_HOME/med-ia/config.toml`, else
//! `~/.config/med-ia/config.toml`. Every key is optional; a missing key means
//! "use the built-in default" (or, for the command line, "let a flag decide").

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// The settings, exactly as they appear in the file.
#[derive(Debug, Default, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// Compression strength, 5 to 100.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<u8>,
    /// Never change a pixel.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lossless_only: Option<bool>,
    /// Drop EXIF, ICC profiles and text chunks.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strip_metadata: Option<bool>,
    /// Output format: `jpeg`, `png`, `webp`, `gif` or `auto`. Absent keeps the
    /// input format.
    #[serde(rename = "type", skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// Scale down to fit: `hd`, `fhd`, `2k`, `4k` or `WIDTHxHEIGHT`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    /// `#rrggbb`, used when transparency is flattened for JPEG output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub background: Option<String>,
}

fn path_from(xdg: Option<OsString>, home: Option<OsString>) -> Option<PathBuf> {
    let base = xdg
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| home.map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("med-ia").join("config.toml"))
}

impl Config {
    /// The default location of the settings file, if the home directory is known.
    pub fn default_path() -> Option<PathBuf> {
        path_from(
            std::env::var_os("XDG_CONFIG_HOME"),
            std::env::var_os("HOME"),
        )
    }

    /// Read a settings file. A missing default file is fine and gives an empty
    /// config; a missing explicit file, or a malformed file, is an error.
    pub fn load(explicit: Option<&Path>) -> Result<Config, String> {
        let (path, required) = match explicit {
            Some(p) => (p.to_path_buf(), true),
            None => match Config::default_path() {
                Some(p) => (p, false),
                None => return Ok(Config::default()),
            },
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let cfg: Config =
                    toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
                Ok(cfg)
            }
            Err(e) if !required && e.kind() == std::io::ErrorKind::NotFound => {
                Ok(Config::default())
            }
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    /// Check every value the way the command line will. Returns the first
    /// problem found.
    pub fn validate(&self) -> Result<(), String> {
        self.options().map(|_| ())
    }

    /// The library options these settings describe, with defaults for absent
    /// keys.
    pub fn options(&self) -> Result<med_ia::Options, String> {
        let mut o = med_ia::Options::default();
        if let Some(l) = self.level {
            o.level = med_ia::Level::new(l).map_err(|e| e.to_string())?;
        }
        o.lossless_only = self.lossless_only.unwrap_or(false);
        o.strip_metadata = self.strip_metadata.unwrap_or(false);
        if let Some(t) = &self.target {
            o.target = t.parse().map_err(|e: med_ia::Error| e.to_string())?;
        }
        if let Some(s) = &self.size {
            o.max_size = Some(s.parse().map_err(|e: med_ia::Error| e.to_string())?);
        }
        if let Some(c) = &self.background {
            o.background = med_ia::parse_color(c).map_err(|e| e.to_string())?;
        }
        if o.lossless_only && o.max_size.is_some() {
            return Err("lossless_only cannot be combined with a size".into());
        }
        if o.lossless_only
            && matches!(
                o.target,
                med_ia::Target::Format(med_ia::Format::Jpeg | med_ia::Format::Gif)
            )
        {
            return Err("lossless_only cannot convert to jpeg or gif".into());
        }
        Ok(o)
    }

    /// Write the settings to `path`, creating the directory if needed. The file
    /// is replaced atomically, and invalid settings are refused before anything
    /// is written.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        self.validate()?;
        let body = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        let text =
            format!("# med-ia settings, shared by the command line and the desktop app.\n{body}");
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let tmp = path.with_extension(format!("toml-tmp-{}", std::process::id()));
        std::fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
        std::fs::rename(&tmp, path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            format!("{}: {e}", path.display())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("med-ia-config-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn full() -> Config {
        Config {
            level: Some(45),
            lossless_only: Some(false),
            strip_metadata: Some(true),
            target: Some("webp".into()),
            size: Some("fhd".into()),
            background: Some("#102030".into()),
        }
    }

    #[test]
    fn save_then_load_round_trips() {
        let path = tmp("roundtrip").join("nested").join("config.toml");
        full().save(&path).unwrap();
        assert_eq!(Config::load(Some(&path)).unwrap(), full());
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("type = \"webp\""), "{text}");
        assert!(text.starts_with('#'));
    }

    #[test]
    fn absent_keys_are_not_written() {
        let path = tmp("sparse").join("c.toml");
        Config {
            level: Some(30),
            ..Config::default()
        }
        .save(&path)
        .unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("level = 30") && !text.contains("size") && !text.contains("type"));
    }

    #[test]
    fn invalid_values_are_refused_and_nothing_is_written() {
        let dir = tmp("invalid");
        let bad = [
            Config {
                level: Some(3),
                ..Config::default()
            },
            Config {
                target: Some("bmp".into()),
                ..Config::default()
            },
            Config {
                size: Some("huge".into()),
                ..Config::default()
            },
            Config {
                background: Some("red".into()),
                ..Config::default()
            },
            Config {
                lossless_only: Some(true),
                size: Some("hd".into()),
                ..Config::default()
            },
            Config {
                lossless_only: Some(true),
                target: Some("jpeg".into()),
                ..Config::default()
            },
        ];
        for (i, c) in bad.iter().enumerate() {
            let path = dir.join(format!("{i}.toml"));
            assert!(c.save(&path).is_err(), "{c:?}");
            assert!(!path.exists());
        }
    }

    #[test]
    fn unknown_keys_and_broken_files_are_errors() {
        let dir = tmp("broken");
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("c.toml");
        std::fs::write(&p, "bogus = 1\n").unwrap();
        assert!(Config::load(Some(&p)).is_err());
        std::fs::write(&p, "level = [").unwrap();
        assert!(Config::load(Some(&p)).is_err());
        assert!(
            Config::load(Some(&dir.join("missing.toml"))).is_err(),
            "explicit file must exist"
        );
    }

    #[test]
    fn options_apply_every_key() {
        let o = full().options().unwrap();
        assert_eq!(o.level.get(), 45);
        assert!(o.strip_metadata && !o.lossless_only);
        assert_eq!(o.target, med_ia::Target::Format(med_ia::Format::Webp));
        assert_eq!(o.max_size, Some(med_ia::Size::FHD));
        assert_eq!(o.background, [0x10, 0x20, 0x30]);
        assert_eq!(
            Config::default().options().unwrap().level,
            med_ia::Level::DEFAULT
        );
    }

    #[test]
    fn default_path_follows_xdg_then_home() {
        let p = |x: Option<&str>, h: Option<&str>| path_from(x.map(Into::into), h.map(Into::into));
        assert_eq!(
            p(Some("/x"), Some("/h")),
            Some(PathBuf::from("/x/med-ia/config.toml"))
        );
        assert_eq!(
            p(None, Some("/h")),
            Some(PathBuf::from("/h/.config/med-ia/config.toml"))
        );
        assert_eq!(
            p(Some(""), Some("/h")),
            Some(PathBuf::from("/h/.config/med-ia/config.toml"))
        );
        assert_eq!(p(None, None), None);
    }
}
