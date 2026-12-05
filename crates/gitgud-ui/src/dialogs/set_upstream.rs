//! Picks the remote branch a local branch tracks.

use crate::app::ViewContext;

pub struct SetUpstream {
    pub branch_name: String,
}

impl SetUpstream {
    pub fn new(branch_name: &str) -> Self {
        Self {
            branch_name: branch_name.into(),
        }
    }

    pub fn title(&self) -> String {
        format!("Set upstream for \"{}\"", self.branch_name)
    }

    pub fn show(&mut self, _ui: &mut egui::Ui, _view: &mut ViewContext) -> bool {
        false
    }
}
