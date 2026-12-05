//! Clones a repository and opens it in a tab.

use crate::app::ViewContext;

#[derive(Default)]
pub struct CloneRepo {}

impl CloneRepo {
    pub fn show(&mut self, _ui: &mut egui::Ui, _view: &mut ViewContext) -> bool {
        false
    }
}
