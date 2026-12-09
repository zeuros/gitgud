//! Finding the repository a folder is in.

use super::*;

/// A repository found from a folder the user picked or dropped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundRepository {
    pub main_worktree_path: PathBuf,
    /// The worktree the folder is in: the main worktree or a linked one.
    pub worktree_path: PathBuf,
}

/// The repository `path` (a folder or a file) is in, walking up to a folder holding `.git`;
/// `None` when it isn't in one, for the UI to offer `git init`.
pub fn find_repository(path: &Path) -> Option<FoundRepository> {
    let folder = if path.is_file() { path.parent()? } else { path };
    let worktree_path = folder
        .ancestors()
        .find(|folder| folder.join(".git").exists())?;
    let worktree_path = PathBuf::from(gitgud_git::worktree::without_trailing_slash(
        worktree_path.to_str()?,
    ));
    let main_worktree_path = Git::new(&worktree_path)
        .git_dirs()
        .ok()
        .and_then(|dirs| {
            let main_worktree =
                main_worktree_of(dirs.common_dir.to_str()?, worktree_path.to_str()?)?;
            Some(PathBuf::from(main_worktree))
        })
        .unwrap_or_else(|| worktree_path.clone());
    Some(FoundRepository {
        main_worktree_path,
        worktree_path,
    })
}
