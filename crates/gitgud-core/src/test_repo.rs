//! A repository in a temp dir, for the tests that run real git.

use std::path::{Path, PathBuf};
use std::process::Command;

use gitgud_git::Git;
use tempfile::TempDir;

pub(crate) struct TestRepo {
    pub root: TempDir,
    pub path: PathBuf,
}

impl TestRepo {
    /// A repo on `main` with one commit adding `a`.
    pub(crate) fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        git_in(root.path(), &["init", "-q", "-b", "main", "repo"]);
        let path = root.path().join("repo");
        // The library's calls don't get the tests' environment: the repo's own config overrides the user's.
        for (key, value) in [
            ("user.name", "Solaire"),
            ("user.email", "solaire@astora"),
            ("commit.gpgsign", "false"),
            ("core.autocrlf", "false"),
        ] {
            git_in(&path, &["config", key, value]);
        }
        let repo = Self { root, path };
        repo.commit("a", "a", "add a");
        repo
    }

    pub(crate) fn git(&self) -> Git {
        Git::new(&self.path)
    }

    pub(crate) fn run(&self, args: &[&str]) -> String {
        git_in(&self.path, args)
    }

    pub(crate) fn write(&self, file: &str, content: &str) {
        std::fs::write(self.path.join(file), content).unwrap();
    }

    pub(crate) fn commit(&self, file: &str, content: &str, message: &str) -> String {
        self.write(file, content);
        self.run(&["add", file]);
        self.run(&["commit", "-q", "-m", message]);
        self.head()
    }

    pub(crate) fn head(&self) -> String {
        self.run(&["rev-parse", "HEAD"])
    }

    /// Does what GitGud's sequence editor does with the todo file.
    #[cfg(unix)]
    pub(crate) fn sequence_editor(&self) -> String {
        use std::os::unix::fs::PermissionsExt;
        let script = self.root.path().join("sequence-editor");
        std::fs::write(
            &script,
            "#!/bin/sh\n\
             if [ -n \"$GITGUD_COPY_REBASE_TODO_TO\" ]; then cp \"$1\" \"$GITGUD_COPY_REBASE_TODO_TO\"; exit 1; fi\n\
             mv \"$GITGUD_MOVE_REBASE_TODO_FROM\" \"$1\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        script.to_string_lossy().into_owned()
    }
}

/// Runs git isolated from the user's config, panicking when it fails; stdout without trailing whitespace.
fn git_in(cwd: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(cwd)
        .env(
            "GIT_CONFIG_GLOBAL",
            if cfg!(windows) { "nul" } else { "/dev/null" },
        )
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Solaire")
        .env("GIT_AUTHOR_EMAIL", "solaire@astora")
        .env("GIT_COMMITTER_NAME", "Solaire")
        .env("GIT_COMMITTER_EMAIL", "solaire@astora")
        .env("GIT_EDITOR", "true")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {}: {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout)
        .trim_end()
        .to_string()
}
