use crate::error::{MetaError, Result};
use crate::model::WriteOptions;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Preserve file creation / access / last-write timestamps when saving tags.
    pub preserve_timestamps: bool,

    /// Keep ID3v1 synced with ID3v2 on MP3 files when ID3v1 already exists.
    pub sync_id3v1: bool,

    /// UI color theme preference (System follows Windows 11 dark/light mode).
    pub theme: ThemeMode,

    /// Show "TagShell でタグを編集" in Windows 11 context menu.
    pub enable_context_menu: bool,

    /// Extensions where the TagShell property sheet tab is registered.
    pub prop_sheet_extensions: Vec<String>,

    /// Extensions where the TagShell Property Handler (Explorer columns / InfoTip) is registered.
    /// Defaults to formats where Windows 11 built-in support is weak or missing to prevent handler conflicts.
    pub prop_handler_extensions: Vec<String>,

    /// Extensions where the TagShell Thumbnail Provider (cover art thumbnails) is registered.
    /// Defaults to formats where Windows 11 built-in thumbnailing is weak or missing.
    pub thumbnail_extensions: Vec<String>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            preserve_timestamps: true,
            sync_id3v1: true,
            theme: ThemeMode::System,
            enable_context_menu: true,
            prop_sheet_extensions: vec![
                "mp3", "flac", "m4a", "m4b", "wav", "ogg", "oga", "opus", "ape", "wma", "mp4",
                "m4v", "mkv", "mka", "webm", "avi",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            // Conservative defaults for Property Handler & Thumbnails: avoid colliding with Windows inbox handlers.
            // Users can freely toggle MP3/FLAC/M4A/MP4/WAV/WMA/AVI in TagShell Settings.
            prop_handler_extensions: vec!["ogg", "oga", "opus", "ape", "mkv", "mka", "webm"]
                .into_iter()
                .map(String::from)
                .collect(),
            thumbnail_extensions: vec!["ogg", "oga", "opus", "ape", "mka"]
                .into_iter()
                .map(String::from)
                .collect(),
        }
    }
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        #[cfg(windows)]
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        #[cfg(not(windows))]
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
            .unwrap_or_else(|| PathBuf::from("."));

        base.join("TagShell").join("config.toml")
    }

    pub fn load() -> Self {
        Self::load_from(&Self::config_path()).unwrap_or_default()
    }

    pub fn load_from(path: &std::path::Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)?;
        toml::from_str(&text).map_err(|e| MetaError::Config(e.to_string()))
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&Self::config_path())
    }

    pub fn save_to(&self, path: &std::path::Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = toml::to_string_pretty(self).map_err(|e| MetaError::Config(e.to_string()))?;
        std::fs::write(path, text)?;
        Ok(())
    }

    pub fn write_options(&self) -> WriteOptions {
        WriteOptions {
            preserve_timestamps: self.preserve_timestamps,
            sync_id3v1: self.sync_id3v1,
        }
    }
}
