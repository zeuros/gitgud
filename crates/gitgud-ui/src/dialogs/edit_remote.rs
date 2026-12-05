//! Renames a remote or changes its URL.

use crate::app::ViewContext;

pub struct EditRemote {
    pub remote_name: String,
}

impl EditRemote {
    pub fn new(remote_name: &str) -> Self {
        Self {
            remote_name: remote_name.into(),
        }
    }

    pub fn title(&self) -> String {
        format!("Edit remote: {}", self.remote_name)
    }

    pub fn show(&mut self, _ui: &mut egui::Ui, _view: &mut ViewContext) -> bool {
        false
    }
}
