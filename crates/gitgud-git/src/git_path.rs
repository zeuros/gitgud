//! Paths inside `.git`, which a linked worktree splits between its git dir and the common dir.

use std::path::{Path, PathBuf};

use crate::shell_pool::shell_quote;

/// In a linked worktree `.git` is a file: its state (HEAD, index, rebase-merge…) lives in `<main>/.git/worktrees/<name>`,
/// while refs are shared with the main repository. Both are equal outside linked worktrees.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GitDirs {
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
}

/// Same split as `git rev-parse --git-path`: refs (but the per-worktree ones), packed-refs and their logs are shared.
fn is_shared(name: &str) -> bool {
    let per_worktree_refs = ["refs/bisect", "refs/worktree", "refs/rewritten"];
    (name.starts_with("refs/")
        && !per_worktree_refs
            .iter()
            .any(|prefix| name.starts_with(prefix)))
        || name == "packed-refs"
        || name.starts_with("logs/refs/")
}

/// Absolute path of `name` inside `.git`, as `git rev-parse --git-path` takes it:
/// `rebase-merge` resolves in the git dir, `refs/stash` in the common dir.
pub fn git_path(dirs: &GitDirs, name: &str) -> PathBuf {
    let dir = if is_shared(name) {
        &dirs.common_dir
    } else {
        &dirs.git_dir
    };
    dir.join(name)
}

/// Rebase todo line amending the current commit with the message in `file`, then deleting it.
pub fn amend_from_file(file: &Path) -> String {
    let mut path = file.to_string_lossy().into_owned();
    // Git's sh on Windows takes forward slashes too, as the todo lines on other platforms have them.
    if cfg!(windows) {
        path = path.replace('\\', "/");
    }
    let quoted = shell_quote(&path);
    format!("exec git commit --amend -F {quoted} && rm {quoted}")
}

#[cfg(test)]
mod tests;
