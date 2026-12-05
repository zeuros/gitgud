//! The repository tabs, the new tab, and the tab shortcuts.

use crate::app::ViewContext;

/// The view's state kept between frames.
#[derive(Default)]
pub struct Tabs {}

pub fn show(ui: &mut egui::Ui, _state: &mut Tabs, _view: &mut ViewContext) {
    let _ = ui;
}
