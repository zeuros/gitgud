//! User settings, kept as JSON in the config directory.

use std::path::{Path, PathBuf};
use std::time::Duration;

use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

pub const DEFAULT_EDITOR_COMMAND: &str = "code -g {file}:{line}";
pub const DEFAULT_AUTO_FETCH_INTERVAL_SECONDS: u64 = 5 * 60;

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
    pub theme: Theme,
    pub git_binary_path: String,
    pub editor_command: String,
    /// Commit message styles the worktree agents are told to follow.
    pub agent_uses_gitmoji: bool,
    pub agent_uses_conventional_commits: bool,
    /// The CLI the last new agent started with.
    pub last_agent_cli: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            zoom_factor: 1.0,
            auto_fetch_interval_seconds: DEFAULT_AUTO_FETCH_INTERVAL_SECONDS,
            theme: Theme::default(),
            git_binary_path: "git".into(),
            editor_command: DEFAULT_EDITOR_COMMAND.into(),
            agent_uses_gitmoji: false,
            agent_uses_conventional_commits: false,
            last_agent_cli: None,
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
    let directories = ProjectDirs::from("", "", "gitgud")?;
    Some(directories.config_dir().join("settings.json"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_gives_the_defaults() {
        let directory = tempfile::tempdir().unwrap();
        let settings = Settings::load_from(&directory.path().join("settings.json")).unwrap();
        assert_eq!(settings, Settings::default());
        assert_eq!(settings.auto_fetch_interval(), Duration::from_secs(300));
    }

    #[test]
    fn saved_settings_load_back() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("nested").join("settings.json");
        let settings = Settings {
            theme: Theme::Ember,
            zoom_factor: 1.25,
            agent_uses_gitmoji: true,
            ..Settings::default()
        };
        settings.save_to(&path).unwrap();
        assert_eq!(Settings::load_from(&path).unwrap(), settings);
    }

    #[test]
    fn missing_fields_take_their_default() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.json");
        std::fs::write(&path, r#"{"theme":"forest"}"#).unwrap();
        let settings = Settings::load_from(&path).unwrap();
        assert_eq!(settings.theme, Theme::Forest);
        assert_eq!(settings.editor_command, DEFAULT_EDITOR_COMMAND);
    }

    #[test]
    fn unknown_theme_falls_back_to_the_system_one() {
        let settings: Settings = serde_json::from_str(r#"{"theme":"retired"}"#).unwrap();
        assert_eq!(settings.theme, Theme::System);
    }

    #[test]
    fn corrupt_file_is_an_error() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("settings.json");
        std::fs::write(&path, "{").unwrap();
        assert!(Settings::load_from(&path).is_err());
    }
}
