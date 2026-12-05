use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{Error, Result};

/// Git's editor: `:` is taken as no editor, keeping messages as git wrote them.
pub const NOOP_EDITOR: &str = ":";

/// Runs git in one worktree. Readers take `&Git`; this signature is what they rely on.
#[derive(Clone, Debug)]
pub struct Git {
    pub cwd: PathBuf,
    pub bin: String,
}

impl Git {
    pub fn new(cwd: impl Into<PathBuf>) -> Self {
        Self {
            cwd: cwd.into(),
            bin: "git".into(),
        }
    }

    pub fn cwd(&self) -> &Path {
        &self.cwd
    }

    /// Runs `git <args>` and returns stdout as text.
    pub fn run(&self, args: &[&str]) -> Result<String> {
        let stdout = self.run_bytes(args)?;
        Ok(String::from_utf8_lossy(&stdout).into_owned())
    }

    /// Runs `git <args>` and returns stdout as bytes.
    pub fn run_bytes(&self, args: &[&str]) -> Result<Vec<u8>> {
        let output = Command::new(&self.bin)
            .args(args)
            .current_dir(&self.cwd)
            .env("GIT_EDITOR", NOOP_EDITOR)
            .output()?;
        if !output.status.success() {
            return Err(Error::Git {
                args: args.iter().map(|arg| arg.to_string()).collect(),
                status: output.status.code(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            });
        }
        Ok(output.stdout)
    }
}
