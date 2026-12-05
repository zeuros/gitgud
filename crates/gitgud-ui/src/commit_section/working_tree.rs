//! The working tree's changes: conflicted, unstaged and staged files.

use egui::RichText;
use gitgud_git::status::{WorkDirStatus, WorkingDirectoryFileChange};

use super::file_list::{FileEntry, FileListView, show_files, view_toggle, working_tree_icon};
use crate::theme;

/// Which list a file is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileList {
    Conflicted,
    Unstaged,
    Staged,
}

/// What the user did in the lists.
#[derive(Clone, Debug, PartialEq)]
pub enum WorkingTreeAction {
    Select {
        path: String,
        list: FileList,
    },
    /// Stages a file: a conflicted file is marked resolved.
    Stage(String),
    Unstage(WorkingDirectoryFileChange),
    StageAll,
    UnstageAll,
}

/// The git command an action runs, `None` for a selection.
pub fn git_args(action: &WorkingTreeAction) -> Option<Vec<String>> {
    let args: Vec<&str> = match action {
        WorkingTreeAction::Select { .. } => return None,
        WorkingTreeAction::Stage(path) => vec!["add", "--", path],
        // A rename's old path is staged as deleted: both go back.
        WorkingTreeAction::Unstage(file) => {
            let mut args = vec!["reset", "-q", "--", file.path.as_str()];
            args.extend(file.old_path.as_deref());
            args
        }
        WorkingTreeAction::StageAll => vec!["add", "--all"],
        WorkingTreeAction::UnstageAll => vec!["reset", "-q", "--", "."],
    };
    Some(args.into_iter().map(str::to_string).collect())
}

fn header(
    ui: &mut egui::Ui,
    title: &str,
    count: usize,
    button: Option<&str>,
    view: &mut FileListView,
) -> bool {
    let mut clicked = false;
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        ui.strong(format!("{title} ({count})"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(label) = button.filter(|_| count > 0) {
                clicked = ui.add(egui::Button::new(label).small()).clicked();
            }
            view_toggle(ui, view);
        });
    });
    ui.separator();
    clicked
}

fn file_rows(
    ui: &mut egui::Ui,
    files: &[WorkingDirectoryFileChange],
    list: FileList,
    selected_path: Option<&str>,
    view: &mut FileListView,
    actions: &mut Vec<WorkingTreeAction>,
    row_menu: &mut RowMenu,
) {
    let button = match list {
        FileList::Conflicted => "Mark resolved",
        FileList::Unstaged => "Stage",
        FileList::Staged => "Unstage",
    };
    let entries: Vec<FileEntry> = files
        .iter()
        .map(|file| FileEntry {
            path: &file.path,
            old_path: file.old_path.as_deref(),
            icon: working_tree_icon(file.kind),
        })
        .collect();
    let id_salt = format!("working_tree_files_{}", list as u8);
    let response = show_files(ui, &id_salt, &entries, view, selected_path, Some(button));
    for (index, row_response) in &response.rows {
        row_menu(row_response, &files[*index], list);
    }
    if let Some(file) = response.button_clicked.map(|index| &files[index]) {
        actions.push(match list {
            FileList::Conflicted | FileList::Unstaged => {
                WorkingTreeAction::Stage(file.path.clone())
            }
            FileList::Staged => WorkingTreeAction::Unstage(file.clone()),
        });
    }
    if let Some(file) = response.clicked.map(|index| &files[index]) {
        actions.push(WorkingTreeAction::Select {
            path: file.path.clone(),
            list,
        });
    }
}

/// Draws a file row's context menu from its response.
pub type RowMenu<'a> = dyn FnMut(&egui::Response, &WorkingDirectoryFileChange, FileList) + 'a;

fn panel_frame() -> egui::Frame {
    egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 4))
}

/// Draws the lists above `form`, which gets the bottom of the panel.
pub fn show(
    ui: &mut egui::Ui,
    status: &WorkDirStatus,
    selected: Option<(&str, FileList)>,
    view: &mut FileListView,
    row_menu: &mut RowMenu,
    form: impl FnOnce(&mut egui::Ui),
) -> Vec<WorkingTreeAction> {
    let palette = theme::palette(ui);
    let mut actions = Vec::new();
    let selected_in = |list: FileList| {
        selected
            .filter(|(_, selected_list)| *selected_list == list)
            .map(|(path, _)| path)
    };

    if !status.conflicted.is_empty() {
        egui::Panel::top("conflicted_files")
            .resizable(true)
            .default_size(140.0)
            .frame(panel_frame())
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_height(28.0);
                    ui.label(
                        RichText::new(format!("Conflicted files ({})", status.conflicted.len()))
                            .strong()
                            .color(palette.warning),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        view_toggle(ui, view);
                    });
                });
                ui.separator();
                file_rows(
                    ui,
                    &status.conflicted,
                    FileList::Conflicted,
                    selected_in(FileList::Conflicted),
                    view,
                    &mut actions,
                    row_menu,
                );
            });
    }
    egui::Panel::bottom("commit_form")
        .resizable(true)
        .default_size(220.0)
        .size_range(150.0..=600.0)
        .frame(panel_frame())
        .show(ui, form);
    let lists_height = ui.available_height();
    egui::Panel::top("unstaged_files")
        .resizable(true)
        .default_size(lists_height / 2.0)
        .size_range(60.0..=(lists_height - 60.0).max(60.0))
        .frame(panel_frame())
        .show(ui, |ui| {
            if header(
                ui,
                "Unstaged files",
                status.unstaged.len(),
                Some("Stage all"),
                view,
            ) {
                actions.push(WorkingTreeAction::StageAll);
            }
            file_rows(
                ui,
                &status.unstaged,
                FileList::Unstaged,
                selected_in(FileList::Unstaged),
                view,
                &mut actions,
                row_menu,
            );
        });
    egui::CentralPanel::default()
        .frame(panel_frame())
        .show(ui, |ui| {
            let title = if status.conflicted.is_empty() {
                "Staged files"
            } else {
                "Resolved files"
            };
            if header(ui, title, status.staged.len(), Some("Unstage all"), view) {
                actions.push(WorkingTreeAction::UnstageAll);
            }
            file_rows(
                ui,
                &status.staged,
                FileList::Staged,
                selected_in(FileList::Staged),
                view,
                &mut actions,
                row_menu,
            );
        });
    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitgud_git::status::FileStatusKind;

    #[test]
    fn unstaging_a_rename_resets_both_paths() {
        let rename = WorkingDirectoryFileChange {
            path: "new.rs".to_string(),
            kind: FileStatusKind::Renamed,
            old_path: Some("old.rs".to_string()),
            staged: true,
            unmerged: None,
        };
        assert_eq!(
            git_args(&WorkingTreeAction::Unstage(rename)).unwrap(),
            ["reset", "-q", "--", "new.rs", "old.rs"]
        );
    }

    #[test]
    fn stages_a_file_by_path() {
        assert_eq!(
            git_args(&WorkingTreeAction::Stage("src/a b.rs".to_string())).unwrap(),
            ["add", "--", "src/a b.rs"]
        );
    }
}
