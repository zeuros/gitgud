//! Staging, unstaging and discarding changed lines from the diff.

use gitgud_git::diff::TextDiff;

use crate::app::ViewContext;
use crate::commit_section::SelectedFile;

/// The side of a diff some lines were selected on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiffEditorSide {
    Original,
    Modified,
}

/// Lines selected in the diff, 1-based and inclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineSelection {
    pub side: DiffEditorSide,
    pub start: usize,
    pub end: usize,
}

/// Buttons drawn by a change of `diff.changes`, e.g. in the gutter or above it in the hunk view.
pub fn change_buttons(
    ui: &mut egui::Ui,
    view: &mut ViewContext,
    file: &SelectedFile,
    diff: &TextDiff,
    change_index: usize,
) {
    let _ = (ui, view, file, diff, change_index);
}

/// The items of the diff's context menu for the selected lines.
pub fn context_menu(
    ui: &mut egui::Ui,
    view: &mut ViewContext,
    file: &SelectedFile,
    diff: &TextDiff,
    lines: LineSelection,
) {
    let _ = (ui, view, file, diff, lines);
}
