//! The left panel: branches, remotes, tags, stashes, worktrees and agents.

use crate::app::ViewContext;

/// The view's state kept between frames.
#[derive(Default)]
pub struct LeftPanel {}

pub fn show(ui: &mut egui::Ui, _state: &mut LeftPanel, _view: &mut ViewContext) {
    ui.label("left_panel");
}
