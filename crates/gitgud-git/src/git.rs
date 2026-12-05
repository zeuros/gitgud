use std::collections::HashMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use crate::git_path::{GitDirs, git_path};
use crate::shell_pool::{self, Output};
use crate::{Error, Result};

/// Git's editor: `:` is taken as no editor, keeping messages as git wrote them.
pub const NOOP_EDITOR: &str = ":";

const LOCK_WAIT: Duration = Duration::from_secs(2);
const LOCK_POLL_INTERVAL: Duration = Duration::from_millis(100);

/// Subcommands that never write the index: they don't wait for `index.lock`.
const READ_ONLY_SUBCOMMANDS: &[&str] = &[
    "--version",
    "log",
    "show",
    "diff",
    "status",
    "rev-parse",
    "rev-list",
    "for-each-ref",
    "reflog",
    "name-rev",
    "ls-remote",
    "cat-file",
    "ls-files",
    "merge-base",
    "describe",
    "blame",
];

/// Git dirs per working directory, asked once; not a repository (yet) isn't kept.
static GIT_DIRS_BY_CWD: LazyLock<Mutex<HashMap<PathBuf, GitDirs>>> =
    LazyLock::new(Default::default);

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
        if needs_lock(args) {
            self.wait_for_lock()?;
        }
        let output = shell_pool::run(&self.cwd, &self.bin, args)?;
        stdout_of(args, output)
    }

    /// Runs `git <args>` with variables added to its environment (a credential, `GIT_REFLOG_ACTION`…).
    pub fn run_with_env<Key: AsRef<OsStr>, Value: AsRef<OsStr>>(
        &self,
        args: &[&str],
        env: &[(Key, Value)],
    ) -> Result<String> {
        self.run_once(args, env, None)
    }

    /// Runs `git <args>` with `input` on its stdin.
    pub fn run_with_input(&self, args: &[&str], input: &[u8]) -> Result<String> {
        self.run_once(args, &[] as &[(&str, &str)], Some(input))
    }

    // Spawned on its own: the pool's shells keep the environment they started with.
    fn run_once<Key: AsRef<OsStr>, Value: AsRef<OsStr>>(
        &self,
        args: &[&str],
        env: &[(Key, Value)],
        input: Option<&[u8]>,
    ) -> Result<String> {
        if needs_lock(args) {
            self.wait_for_lock()?;
        }
        let output = shell_pool::run_once(&self.cwd, &self.bin, args, env, input)?;
        let stdout = stdout_of(args, output)?;
        Ok(String::from_utf8_lossy(&stdout).into_owned())
    }

    /// Where git keeps this worktree's state, which isn't `<cwd>/.git` in a linked worktree.
    pub fn git_dirs(&self) -> Result<GitDirs> {
        let cached = GIT_DIRS_BY_CWD
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .get(&self.cwd)
            .cloned();
        if let Some(dirs) = cached {
            return Ok(dirs);
        }

        let output = self.run(&[
            "rev-parse",
            "--path-format=absolute",
            "--absolute-git-dir",
            "--git-common-dir",
        ])?;
        let mut lines = output.lines();
        let (Some(git_dir), Some(common_dir)) = (lines.next(), lines.next()) else {
            return Err(Error::Parse(format!("git dirs: {output:?}")));
        };
        let dirs = GitDirs {
            git_dir: git_dir.into(),
            common_dir: common_dir.into(),
        };
        GIT_DIRS_BY_CWD
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .insert(self.cwd.clone(), dirs.clone());
        Ok(dirs)
    }

    /// Absolute path of `name` (`rebase-merge`, `refs/stash`…) in this worktree's git dirs.
    pub fn git_path(&self, name: &str) -> Result<PathBuf> {
        Ok(git_path(&self.git_dirs()?, name))
    }

    /// Waits for another git process (a terminal, an IDE…) to release `index.lock`.
    pub fn wait_for_lock(&self) -> Result<()> {
        // Not a repository yet (clone, init…): nothing can hold its lock.
        let Ok(lock_path) = self.git_path("index.lock") else {
            return Ok(());
        };
        let deadline = Instant::now() + LOCK_WAIT;
        while lock_path.exists() {
            if Instant::now() >= deadline {
                return Err(Error::Locked(lock_path));
            }
            std::thread::sleep(LOCK_POLL_INTERVAL);
        }
        Ok(())
    }
}

/// First non-option argument, skipping the values of `-c` and `-C`.
fn subcommand<'a>(args: &[&'a str]) -> Option<&'a str> {
    let mut args = args.iter();
    while let Some(&arg) = args.next() {
        if arg == "-c" || arg == "-C" {
            args.next();
        } else if arg == "--version" || !arg.starts_with('-') {
            return Some(arg);
        }
    }
    None
}

fn needs_lock(args: &[&str]) -> bool {
    !subcommand(args).is_some_and(|subcommand| READ_ONLY_SUBCOMMANDS.contains(&subcommand))
}

fn stdout_of(args: &[&str], output: Output) -> Result<Vec<u8>> {
    if !output.success() {
        return Err(Error::Git {
            args: args.iter().map(|arg| arg.to_string()).collect(),
            status: output.status,
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        });
    }
    Ok(output.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_repo(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("gitgud-git-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Git::new(&dir).run(&["init", "-q"]).unwrap();
        dir
    }

    #[test]
    fn finds_the_subcommand_after_options() {
        assert_eq!(subcommand(&["-c", "core.pager=", "log"]), Some("log"));
        assert_eq!(
            subcommand(&["-C", "/repo", "--no-pager", "commit"]),
            Some("commit")
        );
        assert_eq!(subcommand(&["--version"]), Some("--version"));
        assert!(!needs_lock(&["-c", "a=b", "status"]));
        assert!(needs_lock(&["commit", "-m", "log"]));
        assert!(needs_lock(&[]));
    }

    #[test]
    fn runs_git_and_reports_its_errors() {
        let dir = temp_repo("run");
        let git = Git::new(&dir);
        assert_eq!(
            git.run(&["rev-parse", "--is-inside-work-tree"]).unwrap(),
            "true\n"
        );
        let Err(Error::Git { status, stderr, .. }) = git.run(&["rev-parse", "HEAD"]) else {
            panic!("expected a git error");
        };
        assert_eq!(status, Some(128));
        assert!(stderr.contains("HEAD"), "{stderr}");
    }

    #[test]
    fn passes_env_and_input() {
        let dir = temp_repo("env");
        let git = Git::new(&dir);
        let sha = git
            .run_with_input(&["hash-object", "--stdin"], b"text")
            .unwrap();
        assert_eq!(sha.trim().len(), 40);
        let name = git
            .run_with_env(&["var", "GIT_AUTHOR_IDENT"], &[("GIT_AUTHOR_NAME", "Ada")])
            .unwrap();
        assert!(name.starts_with("Ada <"), "{name}");
    }

    #[test]
    fn splits_git_dirs_in_a_linked_worktree() {
        let dir = temp_repo("dirs");
        let git = Git::new(&dir);
        let identity = [
            ("GIT_AUTHOR_NAME", "Ada"),
            ("GIT_AUTHOR_EMAIL", "ada@example.com"),
            ("GIT_COMMITTER_NAME", "Ada"),
            ("GIT_COMMITTER_EMAIL", "ada@example.com"),
        ];
        git.run_with_env(&["commit", "-q", "--allow-empty", "-m", "first"], &identity)
            .unwrap();
        let linked = dir.with_file_name(format!(
            "{}-linked",
            dir.file_name().unwrap().to_string_lossy()
        ));
        let _ = std::fs::remove_dir_all(&linked);
        git.run(&["worktree", "add", "-q", &linked.to_string_lossy()])
            .unwrap();

        let linked_dirs = Git::new(&linked).git_dirs().unwrap();
        let main_dirs = git.git_dirs().unwrap();
        assert_eq!(linked_dirs.common_dir, main_dirs.common_dir);
        assert_eq!(main_dirs.git_dir, main_dirs.common_dir);
        assert!(
            linked_dirs
                .git_dir
                .starts_with(main_dirs.common_dir.join("worktrees"))
        );
        let _ = std::fs::remove_dir_all(&linked);
    }

    #[test]
    fn waits_for_index_lock_then_gives_up() {
        let dir = temp_repo("lock");
        let git = Git::new(&dir);
        let lock_path = git.git_path("index.lock").unwrap();
        std::fs::write(&lock_path, "").unwrap();
        assert!(matches!(git.run(&["add", "."]), Err(Error::Locked(_))));
        assert!(git.run(&["status"]).is_ok());

        std::thread::scope(|scope| {
            scope.spawn(|| {
                std::thread::sleep(Duration::from_millis(300));
                std::fs::remove_file(&lock_path).unwrap();
            });
            git.run(&["add", "."]).unwrap();
        });
    }
}
