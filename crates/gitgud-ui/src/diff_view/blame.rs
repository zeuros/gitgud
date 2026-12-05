//! Who last changed each line of the selected file.

use crate::app::ViewContext;
use crate::commit_section::SelectedFile;

#[derive(Default)]
pub struct BlameView {}

pub fn show(ui: &mut egui::Ui, state: &mut BlameView, view: &mut ViewContext, file: &SelectedFile) {
    let _ = (state, view, file);
    ui.weak("Blame");
}
