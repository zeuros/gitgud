//! User settings, kept as JSON in the config directory.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub const DEFAULT_EDITOR_COMMAND: &str = "code -g {file}:{line}";
pub const DEFAULT_AUTO_FETCH_INTERVAL_SECONDS: u64 = 5 * 60;
pub const DEFAULT_LOG_COMMIT_COUNT: usize = 100_000;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Dark,
    Light,
    Forest,
    Submarine,
    Darcula,
    Ember,
    /// Follows the system's color scheme. Also what a stored theme that no longer exists becomes.
    #[default]
    #[serde(other)]
    System,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub zoom_factor: f64,
    pub auto_fetch_interval_seconds: u64,
    /// How many commits the log loads.
    pub log_commit_count: usize,
    pub theme: Theme,
    pub git_binary_path: String,
    pub editor_command: String,
    /// The CLI the last new agent started with.
    pub last_agent_cli: Option<String>,
    /// The confirmations "Don't show again" was ticked on.
    pub skipped_confirmations: BTreeSet<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            zoom_factor: 1.0,
            auto_fetch_interval_seconds: DEFAULT_AUTO_FETCH_INTERVAL_SECONDS,
            log_commit_count: DEFAULT_LOG_COMMIT_COUNT,
            theme: Theme::default(),
            git_binary_path: "git".into(),
            editor_command: DEFAULT_EDITOR_COMMAND.into(),
            last_agent_cli: None,
            skipped_confirmations: BTreeSet::new(),
        }
    }
}

impl Settings {
    pub fn auto_fetch_interval(&self) -> Duration {
        Duration::from_secs(self.auto_fetch_interval_seconds)
    }

    /// Settings read from `path`; the defaults when the file doesn't exist.
    pub fn load_from(path: &Path) -> std::io::Result<Self> {
        match std::fs::read(path) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error),
        }
    }

    /// Writes through a temporary file, so a crash never leaves half a file.
    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temporary_path = path.with_extension("json.tmp");
        std::fs::write(&temporary_path, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(temporary_path, path)
    }

    /// The saved settings, or the defaults when there are none or the file is unreadable.
    pub fn load() -> Self {
        settings_path()
            .and_then(|path| Self::load_from(&path).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let path = settings_path().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotFound, "no home directory")
        })?;
        self.save_to(&path)
    }
}

pub fn settings_path() -> Option<PathBuf> {
    Some(crate::persistence::config_dir()?.join("settings.json"))
}

#[cfg(test)]
mod tests;
