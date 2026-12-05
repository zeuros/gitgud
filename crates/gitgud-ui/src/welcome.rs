//! The welcome screen and the new-tab page: open, clone or reopen a repository.

use crate::app::ViewContext;

/// The view's state kept between frames.
#[derive(Default)]
pub struct Welcome {}

pub fn show(ui: &mut egui::Ui, _state: &mut Welcome, _view: &mut ViewContext) {
    ui.label("welcome");
}
