//! JSON files in the config dir, for what is kept between runs (the open repositories, the layout…).

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use directories::ProjectDirs;
use serde::Serialize;
use serde::de::DeserializeOwned;

static CONFIG_DIR_OVERRIDE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Makes `dir` the config dir (`None`: the OS's again), so e2e scenarios never touch the user's files.
pub fn override_config_dir(dir: Option<PathBuf>) {
    *CONFIG_DIR_OVERRIDE.lock().unwrap() = dir;
}

/// GitGud's config dir: `~/.config/gitgud` on Linux (`$XDG_CONFIG_HOME` when set).
pub fn config_dir() -> Option<PathBuf> {
    if let Some(dir) = CONFIG_DIR_OVERRIDE.lock().unwrap().clone() {
        return Some(dir);
    }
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
mod tests;
