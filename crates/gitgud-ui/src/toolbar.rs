//! The toolbar above a repository: undo, pull, push, branch, stash…

use crate::app::ViewContext;

/// The view's state kept between frames.
#[derive(Default)]
pub struct Toolbar {}

pub fn show(ui: &mut egui::Ui, _state: &mut Toolbar, _view: &mut ViewContext) {
    let _ = ui;
}
