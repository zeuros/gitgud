//! The git commands GitGud ran, newest first.

use crate::app::ViewContext;

#[derive(Default)]
pub struct ShellHistory {}

impl ShellHistory {
    pub fn show(&mut self, _ui: &mut egui::Ui, _view: &mut ViewContext) -> bool {
        false
    }
}
