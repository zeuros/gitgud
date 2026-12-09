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

    /// The trimmed output of git run in the base repository when it succeeds, for conditions to wait for.
    pub fn try_git(&self, args: &[&str]) -> Option<String> {
        let output = gitgud_git::test_repo::try_git_in(&self.base, args, &[]);
        output
            .status
            .success()
            .then(|| String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }

    /// The trimmed output of git run in the base repository, for a scenario's assertions.
    pub fn git(&self, args: &[&str]) -> String {
        gitgud_git::test_repo::git_in(&self.base, args)
            .trim()
            .to_owned()
    }
}
