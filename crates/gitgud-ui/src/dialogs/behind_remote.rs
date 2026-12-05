//! A push rejected because the remote branch moved: pull, merge, rebase or force push.

use crate::app::ViewContext;

pub struct BehindRemote {
    pub local_ref: String,
    pub remote_ref: String,
    pub is_diverged: bool,
    /// The worktree that has the local branch checked out, when it's not the current one.
    pub other_worktree_path: Option<String>,
}

impl BehindRemote {
    pub fn new(
        local_ref: &str,
        remote_ref: &str,
        is_diverged: bool,
        other_worktree_path: Option<String>,
    ) -> Self {
        Self {
            local_ref: local_ref.into(),
            remote_ref: remote_ref.into(),
            is_diverged,
            other_worktree_path,
        }
    }

    pub fn show(&mut self, _ui: &mut egui::Ui, _view: &mut ViewContext) -> bool {
        false
    }
}

/// The dialog a failed push opens, when git rejected it because the remote branch is ahead.
pub fn on_git_failed(_args: &[String], _error: &str) -> Option<BehindRemote> {
    None
}
