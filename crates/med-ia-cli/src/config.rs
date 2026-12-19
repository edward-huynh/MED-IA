//! Settings file shared by command-line flags (and, later, the desktop app).
//! Location: `$XDG_CONFIG_HOME/med-ia/config.toml`, else
//! `~/.config/med-ia/config.toml`. Every key is optional.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub level: Option<u8>,
    pub lossless_only: Option<bool>,
    pub strip_metadata: Option<bool>,
    /// jpeg, png, webp, gif or auto.
    #[serde(rename = "type")]
    pub target: Option<String>,
    /// hd, fhd, 2k, 4k or WIDTHxHEIGHT.
    pub size: Option<String>,
    /// #rrggbb, used when flattening transparency for JPEG.
    pub background: Option<String>,
}

pub fn default_path() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("med-ia").join("config.toml"))
}

/// Read a config file. A missing default file is fine; a missing explicit file
/// or a malformed file is an error.
pub fn load(explicit: Option<&PathBuf>) -> Result<Config, String> {
    let (path, required) = match explicit {
        Some(p) => (p.clone(), true),
        None => match default_path() {
            Some(p) => (p, false),
            None => return Ok(Config::default()),
        },
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display())),
        Err(e) if !required && e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}
