//! The commits that changed the selected file.

use crate::app::ViewContext;
use crate::commit_section::SelectedFile;

#[derive(Default)]
pub struct FileHistoryView {}

pub fn show(
    ui: &mut egui::Ui,
    state: &mut FileHistoryView,
    view: &mut ViewContext,
    file: &SelectedFile,
) {
    let _ = (state, view, file);
    ui.weak("History");
}
