//! The operation a worktree stopped in the middle of (rebase, cherry-pick, revert, merge).

use std::path::Path;

use crate::{Git, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GitOperation {
    Rebase,
    CherryPick,
    Revert,
    Merge,
}

impl GitOperation {
    pub fn label(self) -> &'static str {
        match self {
            GitOperation::Rebase => "Rebase",
            GitOperation::CherryPick => "Cherry-pick",
            GitOperation::Revert => "Revert",
            GitOperation::Merge => "Merge",
        }
    }

    /// Whether `git <operation> --skip` exists.
    pub fn can_skip(self) -> bool {
        self != GitOperation::Merge
    }
}

// In priority order: a rebase replaying a merge also leaves MERGE_HEAD. `rebase-apply/rebasing` tells a rebase from a `git am`.
const STATE_FILES: [(GitOperation, &str); 5] = [
    (GitOperation::Rebase, "rebase-merge"),
    (GitOperation::Rebase, "rebase-apply/rebasing"),
    (GitOperation::CherryPick, "CHERRY_PICK_HEAD"),
    (GitOperation::Revert, "REVERT_HEAD"),
    (GitOperation::Merge, "MERGE_HEAD"),
];

/// The operation in progress in the worktree whose git dir is `git_dir`.
pub fn detect_operation_in_progress(git_dir: &Path) -> Option<GitOperation> {
    STATE_FILES
        .iter()
        .find(|(_, name)| git_dir.join(name).exists())
        .map(|(operation, _)| *operation)
}

pub fn operation_in_progress(git: &Git) -> Result<Option<GitOperation>> {
    Ok(detect_operation_in_progress(&git.git_dirs()?.git_dir))
}

#[cfg(test)]
mod tests;
