//! Light/dark preference (port of `src/theme.js`). Same file as the Electron
//! app (`%APPDATA%\MD Converter\preferences.json`, `{"theme": "..."}`), so
//! people upgrading keep their choice.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Theme {
    /// Follow Windows (the default, and the fallback for any bad file).
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    pub fn as_str(self) -> &'static str {
        match self {
            Theme::System => "system",
            Theme::Light => "light",
            Theme::Dark => "dark",
        }
    }

    pub fn parse(value: &str) -> Option<Theme> {
        match value {
            "system" => Some(Theme::System),
            "light" => Some(Theme::Light),
            "dark" => Some(Theme::Dark),
            _ => None,
        }
    }
}

/// Electron's `app.getPath('userData')` for productName "MD Converter".
pub fn default_file() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|dir| Path::new(&dir).join("MD Converter").join("preferences.json"))
}

/// A missing, unreadable or corrupt file must never block startup.
pub fn read_theme(file: &Path) -> Theme {
    std::fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|prefs| prefs.get("theme").and_then(Value::as_str).and_then(Theme::parse))
        .unwrap_or_default()
}

/// Best effort: a read-only profile costs the user persistence, not the
/// session. Returns the error so the caller can log it.
pub fn write_theme(file: &Path, theme: Theme) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(file, json!({ "theme": theme.as_str() }).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("md-converter-prefs-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("MD Converter").join("preferences.json")
    }

    #[test]
    fn round_trips_and_creates_the_folder() {
        let path = file("roundtrip");
        write_theme(&path, Theme::Dark).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), r#"{"theme":"dark"}"#);
        assert_eq!(read_theme(&path), Theme::Dark);
    }

    #[test]
    fn reads_the_electron_file_format() {
        let path = file("electron");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"theme":"light"}"#).unwrap();
        assert_eq!(read_theme(&path), Theme::Light);
    }

    #[test]
    fn anything_unexpected_means_system() {
        let path = file("bad");
        assert_eq!(read_theme(&path), Theme::System, "missing file");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        for content in ["{not json", r#"{"theme":"blue"}"#, r#"{"theme":1}"#, "[]", ""] {
            std::fs::write(&path, content).unwrap();
            assert_eq!(read_theme(&path), Theme::System, "{content}");
        }
    }
}
