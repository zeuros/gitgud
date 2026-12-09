//! A repository in a temp dir, for the tests that run real git (`test-support` feature for other crates).

use std::path::{Path, PathBuf};
use std::process::Command;

use tempfile::TempDir;

use crate::Git;

pub struct TestRepo {
    pub root: TempDir,
    pub path: PathBuf,
}

#[allow(clippy::new_without_default)]
impl TestRepo {
    /// A repo on `main` with one commit adding `a`.
    pub fn new() -> Self {
        let repo = Self::empty();
        repo.commit("a", "a", "add a");
        repo
    }

    /// A repo on `main` without commits.
    pub fn empty() -> Self {
        let root = tempfile::tempdir().unwrap();
        git_in(root.path(), &["init", "-q", "-b", "main", "repo"]);
        let path = root.path().join("repo");
        configure(&path);
        Self { root, path }
    }

    pub fn git(&self) -> Git {
        Git::new(&self.path)
    }

    pub fn run(&self, args: &[&str]) -> String {
        git_in(&self.path, args)
    }

    pub fn write(&self, file: &str, content: &str) {
        let file_path = self.path.join(file);
        std::fs::create_dir_all(file_path.parent().unwrap()).unwrap();
        std::fs::write(file_path, content).unwrap();
    }

    pub fn commit(&self, file: &str, content: &str, message: &str) -> String {
        self.write(file, content);
        self.run(&["add", file]);
        self.run(&["commit", "-q", "-m", message]);
        self.head()
    }

    /// Stages everything and commits it at `date` (`<seconds> <timezone>`), returning the SHA.
    pub fn commit_all_at(&self, message: &str, date: &str) -> String {
        self.run(&["add", "-A"]);
        self.run(&[
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            message,
            "--date",
            date,
        ]);
        self.head()
    }

    pub fn head(&self) -> String {
        self.run(&["rev-parse", "HEAD"])
    }

    /// Does what GitGud's sequence editor does with the todo file.
    #[cfg(unix)]
    pub fn sequence_editor(&self) -> String {
        write_sequence_editor(self.root.path())
    }
}

/// Writes in `dir` a script doing what GitGud's sequence editor does with the todo file; returns its path.
#[cfg(unix)]
pub fn write_sequence_editor(dir: &Path) -> String {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join("sequence-editor");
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

/// The library's calls don't get the tests' environment: the repo's own config overrides the user's.
pub fn configure(path: &Path) {
    for (key, value) in [
        ("user.name", "Solaire"),
        ("user.email", "solaire@astora"),
        ("commit.gpgsign", "false"),
        ("tag.gpgsign", "false"),
        ("core.autocrlf", "false"),
    ] {
        git_in(path, &["config", key, value]);
    }
}

/// Runs git isolated from the user's config, panicking when it fails; stdout without trailing whitespace.
pub fn git_in(cwd: &Path, args: &[&str]) -> String {
    let output = try_git_in(cwd, args, &[]);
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

pub fn try_git_in(cwd: &Path, args: &[&str], extra_env: &[(&str, &str)]) -> std::process::Output {
    Command::new("git")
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
        .envs(extra_env.iter().copied())
        .output()
        .unwrap()
}
