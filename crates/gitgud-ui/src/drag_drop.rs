//! Dragging branches and tags onto commits and branches: merge, rebase, push, move a tag.

use gitgud_core::repos::Repo;

use crate::app::ViewContext;
use crate::left_panel::tree::Node;

/// Makes a left panel row a drag source or a drop target.
pub fn left_panel_row(
    _ui: &mut egui::Ui,
    _response: &egui::Response,
    _node: &Node,
    _view: &mut ViewContext,
) {
}

/// Makes a log row (its chips) a drag source or a drop target; `sha` is the row's commit, or the working tree's row.
pub fn log_row(
    _ui: &mut egui::Ui,
    _response: &egui::Response,
    _repo: &Repo,
    _sha: &str,
    _view: &mut ViewContext,
) {
}
