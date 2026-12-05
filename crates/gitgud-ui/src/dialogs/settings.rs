//! Edits the settings; saving sends [`crate::app::UiAction::SaveSettings`].

use crate::app::ViewContext;

#[derive(Default)]
pub struct SettingsDialog {}

impl SettingsDialog {
    pub fn show(&mut self, _ui: &mut egui::Ui, _view: &mut ViewContext) -> bool {
        false
    }
}
