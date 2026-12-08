//! The demo repositories the scenarios and videos run on, built by `demo/setup-repo.sh`.

use std::path::PathBuf;
use std::process::Command;

use tempfile::TempDir;

pub struct DemoRepos {
    _root: TempDir,
    /// Branches, a linked worktree and unstaged changes.
    pub base: PathBuf,
    /// The same history left in a merge conflict.
    pub conflict: PathBuf,
}

impl DemoRepos {
    pub fn create() -> Self {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().join("demo-base");
        let conflict = root.path().join("demo-conflict");
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/demo/setup-repo.sh");
        let output = Command::new("bash")
            .arg(script)
            .arg(&base)
            .arg(&conflict)
            .output()
            .expect("bash runs the demo repo script");
        assert!(
            output.status.success(),
            "demo repo script failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        Self {
            _root: root,
            base,
            conflict,
        }
    }
}
