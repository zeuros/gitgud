//! JSON files in the config dir, for what is kept between runs (the open repositories…).
//! eframe keeps the window state itself.

use std::io;
use std::path::{Path, PathBuf};

use directories::ProjectDirs;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// GitGud's config dir: `~/.config/gitgud` on Linux (`$XDG_CONFIG_HOME` when set).
pub fn config_dir() -> Option<PathBuf> {
    ProjectDirs::from("com", "gitgud", "GitGud").map(|dirs| dirs.config_dir().to_path_buf())
}

/// A JSON file, written only when its content changed.
pub struct JsonFile {
    path: PathBuf,
    saved_json: Option<String>,
}

impl JsonFile {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            saved_json: None,
        }
    }

    /// `file_name` in the config dir; `None` when the OS gives no home folder.
    pub fn in_config_dir(file_name: &str) -> Option<Self> {
        Some(Self::new(config_dir()?.join(file_name)))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The value saved last; the default when the file is missing or doesn't parse (written by another version).
    pub fn load<T: DeserializeOwned + Default>(&mut self) -> T {
        let Ok(json) = std::fs::read_to_string(&self.path) else {
            return T::default();
        };
        match serde_json::from_str(&json) {
            Ok(value) => {
                self.saved_json = Some(json);
                value
            }
            Err(_) => T::default(),
        }
    }

    /// Writes `value` unless the file already holds it. Written to a temporary file then renamed:
    /// a crash while writing leaves the previous content.
    pub fn save<T: Serialize>(&mut self, value: &T) -> io::Result<()> {
        let json = serde_json::to_string_pretty(value)?;
        if self.saved_json.as_deref() == Some(json.as_str()) {
            return Ok(());
        }

        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut temporary_path = self.path.clone().into_os_string();
        temporary_path.push(".tmp");
        std::fs::write(&temporary_path, &json)?;
        std::fs::rename(&temporary_path, &self.path)?;
        self.saved_json = Some(json);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repos::{SavedRepo, SavedRepos};

    #[test]
    fn saves_and_loads_a_value() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config/repos.json");
        let saved = SavedRepos {
            repos: vec![SavedRepo {
                id: "/a".into(),
                name: "a".into(),
                ..SavedRepo::default()
            }],
            selected_repo_id: Some("/a".into()),
            recent_repo_ids: vec!["/a".into()],
        };

        JsonFile::new(&path).save(&saved).unwrap();

        assert_eq!(JsonFile::new(&path).load::<SavedRepos>(), saved);
    }

    #[test]
    fn a_missing_or_broken_file_gives_the_default() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("repos.json");

        assert_eq!(
            JsonFile::new(&path).load::<SavedRepos>(),
            SavedRepos::default()
        );

        std::fs::write(&path, "{not json").unwrap();
        assert_eq!(
            JsonFile::new(&path).load::<SavedRepos>(),
            SavedRepos::default()
        );
    }

    #[test]
    fn an_unchanged_value_isnt_written_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("repos.json");
        let mut file = JsonFile::new(&path);
        file.save(&SavedRepos::default()).unwrap();
        std::fs::write(&path, "changed elsewhere").unwrap();

        file.save(&SavedRepos::default()).unwrap();

        assert_eq!(std::fs::read_to_string(&path).unwrap(), "changed elsewhere");
    }
}
