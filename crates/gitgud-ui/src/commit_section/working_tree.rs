//! The working tree's changes: conflicted, unstaged and staged files.

use egui::RichText;
use gitgud_git::status::{WorkDirStatus, WorkingDirectoryFileChange};

pub mod selection;
use super::file_list::{
    FileEntry, FileListView, FileMenu, show_files, view_toggle, working_tree_icon,
};
use crate::splitter::{self, Side};
use crate::theme;
use selection::{Click, Selection};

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
        click: Click,
    },
    /// Stages files: conflicted ones are marked resolved.
    Stage(Vec<String>),
    Unstage(Vec<WorkingDirectoryFileChange>),
    StageAll,
    UnstageAll,
}

/// The paths' bytes per git command, under Windows' 32K command line.
const MAX_PATHS_BYTES_PER_COMMAND: usize = 24_000;

/// `command` followed by the paths, split into as many commands as the command line's length needs.
pub fn path_steps<'a>(
    command: &[&str],
    paths: impl IntoIterator<Item = &'a str>,
) -> Vec<Vec<String>> {
    let start = || command.iter().map(|word| word.to_string()).collect();
    let mut steps: Vec<Vec<String>> = Vec::new();
    let mut step: Vec<String> = start();
    let mut step_bytes = 0;
    for path in paths {
        if step_bytes > 0 && step_bytes + path.len() > MAX_PATHS_BYTES_PER_COMMAND {
            steps.push(std::mem::replace(&mut step, start()));
            step_bytes = 0;
        }
        step_bytes += path.len() + 1;
        step.push(path.to_string());
    }
    if step_bytes > 0 {
        steps.push(step);
    }
    steps
}

/// Every path to unstage: a rename's old path is staged as deleted, both go back.
pub fn unstaged_paths<'a>(
    files: impl IntoIterator<Item = &'a WorkingDirectoryFileChange>,
) -> impl Iterator<Item = &'a str> {
    files
        .into_iter()
        .flat_map(|file| std::iter::once(file.path.as_str()).chain(file.old_path.as_deref()))
}

/// The git commands an action runs, `None` for a selection.
pub fn git_steps(action: &WorkingTreeAction) -> Option<Vec<Vec<String>>> {
    let whole = |args: &[&str]| vec![args.iter().map(|arg| arg.to_string()).collect()];
    Some(match action {
        WorkingTreeAction::Select { .. } => return None,
        WorkingTreeAction::Stage(paths) => {
            path_steps(&["add", "--"], paths.iter().map(String::as_str))
        }
        WorkingTreeAction::Unstage(files) => {
            path_steps(&["reset", "-q", "--"], unstaged_paths(files))
        }
        WorkingTreeAction::StageAll => whole(&["add", "--all"]),
        WorkingTreeAction::UnstageAll => whole(&["reset", "-q", "--", "."]),
    })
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
    selection: Option<&Selection>,
    view: &mut FileListView,
    actions: &mut Vec<WorkingTreeAction>,
    row_menu: &mut RowMenu,
) {
    let button = match list {
        FileList::Conflicted => ("Resolved", "Mark resolved"),
        FileList::Unstaged => ("Stage", "Stage"),
        FileList::Staged => ("Unstage", "Unstage"),
    };
    let entries: Vec<FileEntry> = files
        .iter()
        .map(|file| FileEntry {
            path: &file.path,
            old_path: file.old_path.as_deref(),
            icon: working_tree_icon(file.kind),
        })
        .collect();
    let selected_paths = selection
        .map(|selected| selected.paths_in(list))
        .unwrap_or_default();
    // A row inside the selection acts for all of it, another row for itself.
    let targets = |index: usize| -> Vec<&WorkingDirectoryFileChange> {
        if selected_paths.contains(files[index].path.as_str()) {
            let selected = files
                .iter()
                .filter(|file| selected_paths.contains(file.path.as_str()));
            selected.collect()
        } else {
            vec![&files[index]]
        }
    };
    let id_salt = format!("working_tree_files_{}", list as u8);
    let last_selected_path = selection
        .filter(|selected| selected.list == list)
        .and_then(|selected| selected.paths.last())
        .map(String::as_str);
    let response = show_files(
        ui,
        &id_salt,
        &entries,
        view,
        &selected_paths,
        last_selected_path,
        Some(button),
    );
    for (index, row_response) in &response.rows {
        row_menu(FileMenu::Context(row_response), &targets(*index), list);
    }
    for (indexes, folder_response) in &response.folder_rows {
        let files_under: Vec<&WorkingDirectoryFileChange> =
            indexes.iter().map(|index| &files[*index]).collect();
        row_menu(FileMenu::Context(folder_response), &files_under, list);
    }
    if response.has_keyboard && response.clicked.is_none() && !selected_paths.is_empty() {
        let selected: Vec<&WorkingDirectoryFileChange> = files
            .iter()
            .filter(|file| selected_paths.contains(file.path.as_str()))
            .collect();
        row_menu(FileMenu::Shortcuts(ui), &selected, list);
    }
    if let Some(index) = response.button_clicked {
        let targets = targets(index);
        actions.push(match list {
            FileList::Conflicted | FileList::Unstaged => {
                WorkingTreeAction::Stage(targets.iter().map(|file| file.path.clone()).collect())
            }
            FileList::Staged => WorkingTreeAction::Unstage(targets.into_iter().cloned().collect()),
        });
    }
    if let Some(file) = response.clicked.map(|index| &files[index]) {
        let visible_paths: Vec<&str> = response
            .visible_files
            .iter()
            .map(|index| files[*index].path.as_str())
            .collect();
        actions.push(WorkingTreeAction::Select {
            path: file.path.clone(),
            list,
            click: selection::click_kind(
                response.modifiers,
                selection,
                list,
                &visible_paths,
                &file.path,
            ),
        });
    }
}

/// Draws a file row's context menu, or runs its shortcuts; it acts on the files given.
pub type RowMenu<'a> = dyn FnMut(FileMenu, &[&WorkingDirectoryFileChange], FileList) + 'a;

/// The smallest height of the unstaged and staged lists.
const MIN_LIST_HEIGHT: f32 = 60.0;

/// The unstaged list's height: its `share` of `lists_height`, leaving each list its minimum.
fn unstaged_height(share: f32, lists_height: f32) -> f32 {
    (share * lists_height).clamp(
        MIN_LIST_HEIGHT,
        (lists_height - MIN_LIST_HEIGHT).max(MIN_LIST_HEIGHT),
    )
}

fn panel_frame() -> egui::Frame {
    egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 4))
}

/// Draws the lists above `form`, which gets the bottom of the panel.
pub fn show(
    ui: &mut egui::Ui,
    status: &WorkDirStatus,
    selection: Option<&Selection>,
    view: &mut FileListView,
    row_menu: &mut RowMenu,
    form: impl FnOnce(&mut egui::Ui),
) -> Vec<WorkingTreeAction> {
    let palette = theme::palette(ui);
    let mut actions = Vec::new();

    if !status.conflicted.is_empty() {
        let conflicted = egui::Panel::top("conflicted_files")
            .resizable(true)
            .show_separator_line(false)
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
                    selection,
                    view,
                    &mut actions,
                    row_menu,
                );
            });
        splitter::paint(ui, "conflicted_files", &conflicted.response, Side::Top);
    }
    let commit_form = egui::Panel::bottom("commit_form")
        .resizable(true)
        .show_separator_line(false)
        .default_size(220.0)
        .size_range(150.0..=600.0)
        .frame(panel_frame())
        .show(ui, form);
    splitter::paint(ui, "commit_form", &commit_form.response, Side::Bottom);
    // The split is kept as a share of the lists' height, so a smaller window or zoom shrinks both lists.
    let lists_height = ui.available_height();
    let share_id = ui.scope_id().with("unstaged_share");
    let share = ui.data(|data| data.get_temp(share_id)).unwrap_or(0.5);
    let unstaged_height = unstaged_height(share, lists_height);
    let unstaged_id = ui.scope_id().with_salt(egui::IdSalt::new("unstaged_files"));
    let outer_rect = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(0.0, unstaged_height));
    ui.data_mut(|data| data.insert_persisted(unstaged_id, egui::PanelState { outer_rect }));
    let unstaged = egui::Panel::top("unstaged_files")
        .resizable(true)
        .show_separator_line(false)
        .size_range(MIN_LIST_HEIGHT..=(lists_height - MIN_LIST_HEIGHT).max(MIN_LIST_HEIGHT))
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
                selection,
                view,
                &mut actions,
                row_menu,
            );
        });
    splitter::paint(ui, "unstaged_files", &unstaged.response, Side::Top);
    let resized_height = unstaged.response.rect.height();
    if (resized_height - unstaged_height).abs() > 0.5 && lists_height > 0.0 {
        ui.data_mut(|data| data.insert_temp(share_id, resized_height / lists_height));
    }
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
                selection,
                view,
                &mut actions,
                row_menu,
            );
        });
    actions
}

#[cfg(test)]
mod tests;
