//! User settings, stored as TOML.

use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ColorScheme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum EngineChoice {
    #[default]
    Pdflatex,
    Xelatex,
    Lualatex,
    Tectonic,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub color_scheme: ColorScheme,
    pub reduce_motion: bool,
    pub editor_font_size: u32,
    pub live_preview: bool,
    /// Idle time after the last keystroke before a live build starts.
    pub live_debounce_ms: u64,
    /// Follow every keystroke with the snapshotting XeTeX engine (Linux and macOS).
    pub realtime: bool,
    /// Replace its pages with exact ones of the project's engine when typing stops.
    pub exact_pass: bool,
    /// Idle time before that.
    pub exact_delay_ms: u64,
    pub engine: EngineChoice,
    /// The preview has a window of its own.
    pub preview_detached: bool,
    /// Ask GitHub once a day whether a newer version is out.
    pub check_updates: bool,
    /// When it last answered (seconds since 1970), and with which newer version.
    pub update_checked_at: u64,
    pub latest_version: Option<String>,
    /// The version the user does not want to hear about again.
    pub dismissed_version: Option<String>,
    /// Ask the git remote of a project for new commits when it is opened.
    pub check_remote: bool,
    /// Folder that was open when texio was last closed.
    pub last_folder: Option<std::path::PathBuf>,
    /// Main file chosen by hand per project folder (folder path → main file path).
    pub main_files: std::collections::BTreeMap<String, String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            color_scheme: ColorScheme::System,
            reduce_motion: false,
            editor_font_size: 13,
            live_preview: true,
            live_debounce_ms: 250,
            realtime: true,
            exact_pass: true,
            exact_delay_ms: 1500,
            engine: EngineChoice::Pdflatex,
            preview_detached: false,
            check_updates: true,
            update_checked_at: 0,
            latest_version: None,
            dismissed_version: None,
            check_remote: true,
            last_folder: None,
            main_files: Default::default(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("could not read or write settings: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid settings file: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("could not serialize settings: {0}")]
    Serialize(#[from] toml::ser::Error),
}

impl Settings {
    /// Loads settings; a missing file yields the defaults.
    pub fn load(path: &Path) -> Result<Self, SettingsError> {
        match std::fs::read_to_string(path) {
            Ok(s) => Ok(toml::from_str(&s)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), SettingsError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, toml::to_string_pretty(self)?)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_partial_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("cfg/settings.toml");
        assert_eq!(Settings::load(&path).unwrap(), Settings::default());

        let s = Settings {
            engine: EngineChoice::Tectonic,
            ..Settings::default()
        };
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path).unwrap(), s);

        std::fs::write(&path, "live_debounce_ms = 400\n").unwrap();
        let partial = Settings::load(&path).unwrap();
        assert_eq!(partial.live_debounce_ms, 400);
        assert_eq!(partial.editor_font_size, 13);
    }
}
