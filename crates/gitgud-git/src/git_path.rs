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
    let quoted = shell_quote(&file.to_string_lossy());
    format!("exec git commit --amend -F {quoted} && rm {quoted}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn worktree() -> GitDirs {
        GitDirs {
            git_dir: "/repo/.git/worktrees/wt".into(),
            common_dir: "/repo/.git".into(),
        }
    }

    #[test]
    fn keeps_the_per_worktree_state_in_the_worktree_git_dir() {
        for name in ["index.lock", "rebase-merge", "FETCH_HEAD", "MERGE_HEAD"] {
            assert_eq!(
                git_path(&worktree(), name),
                Path::new("/repo/.git/worktrees/wt").join(name)
            );
        }
        assert_eq!(
            git_path(&worktree(), "refs/bisect/bad"),
            Path::new("/repo/.git/worktrees/wt/refs/bisect/bad")
        );
    }

    #[test]
    fn shares_refs_with_the_main_repository() {
        assert_eq!(
            git_path(&worktree(), "refs/stash"),
            Path::new("/repo/.git/refs/stash")
        );
        assert_eq!(
            git_path(&worktree(), "packed-refs"),
            Path::new("/repo/.git/packed-refs")
        );
    }

    #[test]
    fn amend_from_file_quotes_the_path_for_the_shell() {
        assert_eq!(
            amend_from_file(Path::new("/my repo/it's")),
            r"exec git commit --amend -F '/my repo/it'\''s' && rm '/my repo/it'\''s'"
        );
    }
}
