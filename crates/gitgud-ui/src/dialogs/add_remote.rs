//! Adds a remote: name and URL.

use crate::app::ViewContext;

#[derive(Default)]
pub struct AddRemote {}

impl AddRemote {
    pub fn show(&mut self, _ui: &mut egui::Ui, _view: &mut ViewContext) -> bool {
        false
    }
}
