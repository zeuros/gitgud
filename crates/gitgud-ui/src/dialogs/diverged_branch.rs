//! Checking out a local branch that diverged from its upstream: reset it or merge.

use crate::app::ViewContext;

pub struct DivergedBranch {
    pub local_branch: String,
    pub remote_branch: String,
}

impl DivergedBranch {
    pub fn new(local_branch: &str, remote_branch: &str) -> Self {
        Self {
            local_branch: local_branch.into(),
            remote_branch: remote_branch.into(),
        }
    }

    pub fn show(&mut self, _ui: &mut egui::Ui, _view: &mut ViewContext) -> bool {
        false
    }
}
