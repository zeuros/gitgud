//! The right panel: the working tree's changes and the commit form, or the selected commit's details.

use crate::app::ViewContext;

/// The view's state kept between frames.
#[derive(Default)]
pub struct CommitSection {}

pub fn show(ui: &mut egui::Ui, _state: &mut CommitSection, _view: &mut ViewContext) {
    ui.label("commit_section");
}
