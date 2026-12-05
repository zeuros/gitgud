//! Staging, unstaging and discarding changed lines from the diff.

use egui::{Button, Id, Modal, RichText};
use gitgud_core::repos::Refresh;
use gitgud_git::diff::{LineChange, TextDiff};
use gitgud_git::patch::{self, PatchAction};

use crate::app::ViewContext;
use crate::commit_section::{FileList, SelectedFile};
use crate::theme;
use crate::toasts::Toast;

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

/// A discard waiting for the user's confirmation, kept in egui's memory.
#[derive(Clone, Debug)]
struct PendingDiscard {
    patch: String,
    /// What is discarded: "this change", "line 4"…
    what: String,
}

const PENDING_DISCARD_ID: &str = "hunk-actions-pending-discard";

/// Buttons drawn by a change of `diff.changes`, e.g. in the gutter or above it in the hunk view.
pub fn change_buttons(
    ui: &mut egui::Ui,
    view: &mut ViewContext,
    file: &SelectedFile,
    diff: &TextDiff,
    change_index: usize,
) {
    let Some((path, list)) = working_tree_file(file) else {
        return;
    };
    let Some(patch) = patch::changes_patch(diff, path, &[change_index]) else {
        return;
    };

    let palette = theme::palette(ui);
    ui.horizontal(|ui| match list {
        FileList::Unstaged => {
            if ui
                .small_button("Stage")
                .on_hover_text("Stage this change")
                .clicked()
            {
                apply(view, &patch, PatchAction::Stage);
            }
            let discard = Button::new(RichText::new("Discard").color(palette.danger)).small();
            if ui
                .add(discard)
                .on_hover_text("Discard this change")
                .clicked()
            {
                ask_discard(ui, patch.clone(), "this change".into());
            }
        }
        FileList::Staged => {
            if ui
                .small_button("Unstage")
                .on_hover_text("Unstage this change")
                .clicked()
            {
                apply(view, &patch, PatchAction::Unstage);
            }
        }
        FileList::Conflicted => {}
    });
}

/// The items of the diff's context menu for the selected lines.
pub fn context_menu(
    ui: &mut egui::Ui,
    view: &mut ViewContext,
    file: &SelectedFile,
    diff: &TextDiff,
    lines: LineSelection,
) {
    let Some((path, list)) = working_tree_file(file) else {
        return;
    };
    let is_single_line = lines.start == lines.end;
    let in_original = lines.side == DiffEditorSide::Original;
    let reverting_patch = patch::reverting_patch(diff, path, lines.start, lines.end, in_original);

    match list {
        FileList::Unstaged => {
            let staging_patch = match lines.side {
                DiffEditorSide::Modified => {
                    patch::staging_patch(diff, path, lines.start, lines.end)
                }
                DiffEditorSide::Original => patch::changes_patch(
                    diff,
                    path,
                    &changes_with_original_lines(&diff.changes, lines.start, lines.end),
                ),
            };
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
                ask_discard(ui, patch, describe_lines(lines));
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

/// The path and list of a working tree file whose lines can be staged or unstaged.
fn working_tree_file(file: &SelectedFile) -> Option<(&str, FileList)> {
    match file {
        SelectedFile::WorkingTree { path, list } if *list != FileList::Conflicted => {
            Some((path.as_str(), *list))
        }
        _ => None,
    }
}

/// Indexes of the changes with original lines in `start..=end`: staging them from the original side stages them whole.
fn changes_with_original_lines(changes: &[LineChange], start: usize, end: usize) -> Vec<usize> {
    changes
        .iter()
        .enumerate()
        .filter(|(_, change)| {
            change.original_end != 0 && change.original_start <= end && change.original_end >= start
        })
        .map(|(index, _)| index)
        .collect()
}

fn describe_lines(lines: LineSelection) -> String {
    if lines.start == lines.end {
        format!("line {}", lines.start)
    } else {
        format!("lines {} to {}", lines.start, lines.end)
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
    let modal = Modal::new(Id::unique("hunk-actions-discard-modal")).show(ui.ctx(), |ui| {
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
mod tests {
    use super::*;

    fn change(
        original_start: usize,
        original_end: usize,
        modified_start: usize,
        modified_end: usize,
    ) -> LineChange {
        LineChange {
            original_start,
            original_end,
            modified_start,
            modified_end,
        }
    }

    #[test]
    fn finds_the_changes_with_selected_original_lines() {
        let changes = [change(1, 0, 2, 2), change(3, 4, 4, 4), change(6, 6, 6, 0)];
        assert_eq!(changes_with_original_lines(&changes, 1, 3), [1]);
        assert_eq!(changes_with_original_lines(&changes, 4, 6), [1, 2]);
        assert_eq!(
            changes_with_original_lines(&changes, 5, 5),
            [] as [usize; 0]
        );
    }

    #[test]
    fn stages_only_working_tree_files_outside_conflicts() {
        let file = |list| SelectedFile::WorkingTree {
            path: "a.txt".into(),
            list,
        };
        assert_eq!(
            working_tree_file(&file(FileList::Unstaged)),
            Some(("a.txt", FileList::Unstaged))
        );
        assert_eq!(working_tree_file(&file(FileList::Conflicted)), None);
    }
}
