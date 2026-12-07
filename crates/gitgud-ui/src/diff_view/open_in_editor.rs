//! "Open in Editor at This Line": runs the editor command on the diff side's cursor line.

use std::process::Command;

use gitgud_core::editor_command::editor_command_args;
use gitgud_core::settings::DEFAULT_EDITOR_COMMAND;
use gitgud_git::commit::FileStatus;
use rustext_egui::{DiffDocument, MouseTarget};

use crate::app::ViewContext;
use crate::commit_section::SelectedFile;
use crate::commit_section::menus::spawn_detached;
use crate::toasts::Toast;

/// Which side of the diff was right-clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Old,
    New,
}

/// The 0-based line under the pointer, on text or its line number.
pub fn hovered_line(target: Option<&MouseTarget>) -> Option<usize> {
    match target? {
        MouseTarget::Text { position } | MouseTarget::Empty { position } => Some(position.line),
        MouseTarget::LineNumber { line } => Some(*line),
        _ => None,
    }
}

/// The menu item, at the right-clicked line or else the cursor's; the old side of a rename opens its old path.
pub fn menu_item(
    ui: &mut egui::Ui,
    view: &mut ViewContext,
    file: &SelectedFile,
    document: &DiffDocument,
    side: Side,
    right_clicked_line: Option<usize>,
) {
    if !crate::menu::button(ui, "Open in Editor at This Line").clicked() {
        return;
    }
    let state = match side {
        Side::Old => &document.old,
        Side::New => &document.new,
    };
    let cursor_line = || {
        state
            .text()
            .line_of_offset(state.selections().primary().start())
    };
    let line = right_clicked_line.unwrap_or_else(cursor_line) + 1;
    open(view, side_path(file, side), line);
    ui.close();
}

pub fn side_path(file: &SelectedFile, side: Side) -> &str {
    match (file, side) {
        (SelectedFile::WorkingTree { path, .. }, _) => path,
        (SelectedFile::Committed(file), Side::Old) => match &file.status {
            FileStatus::Renamed { old_path } | FileStatus::Copied { old_path } => old_path,
            _ => &file.path,
        },
        (SelectedFile::Committed(file), Side::New) => &file.path,
    }
}

fn open(view: &mut ViewContext, path: &str, line: usize) {
    let Some(repo) = view.repos.current() else {
        return;
    };
    let full_path = repo.cwd().join(path);
    if !full_path.exists() {
        view.toasts.push(Toast::warning(format!(
            "{path} doesn't exist in the working directory"
        )));
        return;
    }
    let command = match view.settings.editor_command.trim() {
        "" => DEFAULT_EDITOR_COMMAND,
        command => command,
    };
    let arguments = editor_command_args(command, &full_path.to_string_lossy(), line);
    let Some((program, arguments)) = arguments.split_first() else {
        return;
    };
    let spawned = spawn_detached(
        Command::new(program)
            .args(arguments)
            .current_dir(repo.cwd()),
    );
    if let Err(error) = spawned {
        view.toasts.push(
            Toast::error("Couldn't run the editor command (set it in Settings)")
                .with_detail(error.to_string()),
        );
    }
}

#[cfg(test)]
mod tests;
