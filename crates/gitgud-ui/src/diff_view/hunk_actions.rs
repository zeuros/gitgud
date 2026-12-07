//! Staging, unstaging and discarding changed lines from the diff.

use egui::{Button, Id, RichText};
use gitgud_core::repos::Refresh;
use gitgud_git::patch::{self, PatchAction};
use rustext_diff::{LineSelection, PatchDirection, build_patch};
use rustext_egui::{DiffDocument, HunkAction};

use crate::app::ViewContext;
use crate::commit_section::{FileList, SelectedFile};
use crate::theme;
use crate::toasts::Toast;

/// A discard waiting for the user's confirmation, kept in egui's memory.
#[derive(Clone, Debug)]
struct PendingDiscard {
    patch: String,
    /// What is discarded: "this change", "line 4"…
    what: String,
}

const PENDING_DISCARD_ID: &str = "hunk-actions-pending-discard";

const UNSTAGED_ACTIONS: [&str; 2] = ["Stage", "Discard"];
const STAGED_ACTIONS: [&str; 1] = ["Unstage"];

/// The actions above each hunk of `file`'s diff.
pub fn labels(file: &SelectedFile) -> &'static [&'static str] {
    match working_tree_file(file) {
        Some((_, FileList::Unstaged)) => &UNSTAGED_ACTIONS,
        Some((_, FileList::Staged)) => &STAGED_ACTIONS,
        _ => &[],
    }
}

/// Runs the hunk action clicked, the labels being [`labels`]'s.
pub fn on_hunk_action(
    ui: &egui::Ui,
    view: &mut ViewContext,
    file: &SelectedFile,
    document: &DiffDocument,
    action: HunkAction,
) {
    let Some((path, list)) = working_tree_file(file) else {
        return;
    };
    let lines = LineSelection::hunk(document.diff(), action.hunk_index);
    match (list, action.action_index) {
        (FileList::Unstaged, 0) => {
            if let Some(patch) = line_patch(document, &lines, PatchDirection::Stage, path) {
                apply(view, &patch, PatchAction::Stage);
            }
        }
        (FileList::Unstaged, _) => {
            if let Some(patch) = line_patch(document, &lines, PatchDirection::Revert, path) {
                ask_discard(ui, patch, "this change".into());
            }
        }
        (FileList::Staged, _) => {
            if let Some(patch) = line_patch(document, &lines, PatchDirection::Revert, path) {
                apply(view, &patch, PatchAction::Unstage);
            }
        }
        (FileList::Conflicted, _) => {}
    }
}

/// The items of the diff's context menu for the selected lines.
pub fn context_menu(
    ui: &mut egui::Ui,
    view: &mut ViewContext,
    file: &SelectedFile,
    document: &DiffDocument,
) {
    let Some((path, list)) = working_tree_file(file) else {
        return;
    };
    let lines = changed_lines(document);
    let line_count = lines.old_lines.len() + lines.new_lines.len();
    let is_single_line = line_count == 1;
    let reverting_patch = line_patch(document, &lines, PatchDirection::Revert, path);

    match list {
        FileList::Unstaged => {
            let staging_patch = line_patch(document, &lines, PatchDirection::Stage, path);
            let stage_label = if is_single_line {
                "Stage this line"
            } else {
                "Stage lines"
            };
            if let Some(patch) = menu_item(ui, stage_label, staging_patch) {
                apply(view, &patch, PatchAction::Stage);
            }

            let discard_label = if is_single_line {
                "Discard this line"
            } else {
                "Discard lines"
            };
            if let Some(patch) = menu_item(ui, discard_label, reverting_patch) {
                ask_discard(ui, patch, describe_lines(line_count));
            }
        }
        FileList::Staged => {
            let unstage_label = if is_single_line {
                "Unstage this line"
            } else {
                "Unstage lines"
            };
            if let Some(patch) = menu_item(ui, unstage_label, reverting_patch) {
                apply(view, &patch, PatchAction::Unstage);
            }
        }
        FileList::Conflicted => {}
    }
}

/// The selected lines that changed, the only ones a patch holds.
fn changed_lines(document: &DiffDocument) -> LineSelection {
    let mut lines = document.selected_lines();
    let hunks = &document.diff().hunks;
    lines
        .old_lines
        .retain(|line| hunks.iter().any(|hunk| hunk.old.contains(*line)));
    lines
        .new_lines
        .retain(|line| hunks.iter().any(|hunk| hunk.new.contains(*line)));
    lines
}

fn line_patch(
    document: &DiffDocument,
    lines: &LineSelection,
    direction: PatchDirection,
    path: &str,
) -> Option<String> {
    build_patch(
        document.diff(),
        document.old.text(),
        document.new.text(),
        lines,
        direction,
        path,
    )
}

fn describe_lines(line_count: usize) -> String {
    if line_count == 1 {
        "this line".into()
    } else {
        format!("these {line_count} lines")
    }
}

/// A menu item, disabled without a patch; the patch once clicked.
fn menu_item(ui: &mut egui::Ui, label: &str, patch: Option<String>) -> Option<String> {
    let clicked = ui
        .add_enabled(patch.is_some(), Button::new(label))
        .clicked();
    if !clicked {
        return None;
    }

    ui.close();
    patch
}

/// The path and list of a working tree file whose lines can be staged or unstaged.
fn working_tree_file(file: &SelectedFile) -> Option<(&str, FileList)> {
    match file {
        SelectedFile::WorkingTree { path, list } if *list != FileList::Conflicted => {
            Some((path.as_str(), *list))
        }
        _ => None,
    }
}

/// Writes the patch to the git dir and runs `git apply` on it.
fn apply(view: &mut ViewContext, patch: &str, action: PatchAction) {
    let Some(repo) = view.repos.current() else {
        return;
    };
    match patch::write_patch(&repo.git(), patch, action) {
        Ok(args) => {
            let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
            view.git(&arg_refs, Refresh::Status);
        }
        Err(error) => view
            .toasts
            .push(Toast::error("Couldn't write the patch").with_detail(error.to_string())),
    }
}

fn ask_discard(ui: &egui::Ui, patch: String, what: String) {
    ui.data_mut(|data| {
        data.insert_temp(
            Id::unique(PENDING_DISCARD_ID),
            PendingDiscard { patch, what },
        )
    });
}

/// The modal confirming a pending discard; the diff view draws it once a pass.
pub fn show_discard_confirmation(ui: &egui::Ui, view: &mut ViewContext) {
    let pending_id = Id::unique(PENDING_DISCARD_ID);
    let Some(pending) = ui.data(|data| data.get_temp::<PendingDiscard>(pending_id)) else {
        return;
    };
    let palette = theme::palette(ui);
    let mut is_confirmed = false;
    let mut is_cancelled = false;
    let modal =
        theme::modal(ui.ctx(), Id::unique("hunk-actions-discard-modal")).show(ui.ctx(), |ui| {
            ui.set_max_width(360.0);
            ui.heading("Discard changes?");
            ui.label(format!("Discard {}? This can't be undone.", pending.what));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let discard = Button::new(RichText::new("Discard").color(palette.danger));
                is_confirmed = ui.add(discard).clicked();
                is_cancelled = ui.button("Cancel").clicked();
            });
        });
    if !is_confirmed && !is_cancelled && !modal.should_close() {
        return;
    }

    ui.data_mut(|data| data.remove::<PendingDiscard>(pending_id));
    if is_confirmed {
        apply(view, &pending.patch, PatchAction::Discard);
    }
}

#[cfg(test)]
mod tests;
