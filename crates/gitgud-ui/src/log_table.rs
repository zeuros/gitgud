//! The log: a virtualized table of commits with the graph, and its search.

use crate::app::ViewContext;

/// The view's state kept between frames.
#[derive(Default)]
pub struct LogTable {}

pub fn show(ui: &mut egui::Ui, _state: &mut LogTable, _view: &mut ViewContext) {
    ui.label("log_table");
}
