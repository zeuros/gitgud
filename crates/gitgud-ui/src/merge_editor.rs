//! A conflicted file: pick each region's side or edit it, then save and mark it resolved.

use crate::app::ViewContext;

#[derive(Default)]
pub struct MergeEditor {}

/// `path` is relative to the worktree.
pub fn show(ui: &mut egui::Ui, state: &mut MergeEditor, view: &mut ViewContext, path: &str) {
    let _ = (state, view, path);
    ui.weak("Merge editor");
}
