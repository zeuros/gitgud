//! The central panel while a file is selected: its diff, blame or history, or the merge editor.

pub mod blame;
pub mod file_history;
pub mod hunk_actions;

use gitgud_git::diff::{DiffSide, DiffSides};

use crate::app::ViewContext;
use crate::commit_section::{FileList, SelectedFile};
use crate::merge_editor;

/// What the panel shows for the selected file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    Diff,
    Blame,
    History,
}

/// The view's state kept between frames.
#[derive(Default)]
pub struct DiffViewState {
    pub tool: Tool,
    pub blame: blame::BlameView,
    pub history: file_history::FileHistoryView,
    pub merge_editor: merge_editor::MergeEditor,
}

/// Which versions of the file the diff compares.
pub fn diff_sides(file: &SelectedFile) -> DiffSides {
    match file {
        SelectedFile::Committed(file) => DiffSides {
            before: DiffSide::Revision(
                file.base_commitish
                    .clone()
                    .unwrap_or_else(|| format!("{}^", file.commitish)),
            ),
            after: DiffSide::Revision(file.commitish.clone()),
        },
        SelectedFile::WorkingTree {
            list: FileList::Staged,
            ..
        } => DiffSides {
            before: DiffSide::Revision("HEAD".to_string()),
            after: DiffSide::Revision(String::new()),
        },
        SelectedFile::WorkingTree { .. } => DiffSides {
            before: DiffSide::Revision(String::new()),
            after: DiffSide::WorkingTree,
        },
    }
}

/// `selected_file` is set to `None` to close the panel.
pub fn show(
    ui: &mut egui::Ui,
    state: &mut DiffViewState,
    view: &mut ViewContext,
    selected_file: &mut Option<SelectedFile>,
) {
    let Some(file) = selected_file.clone() else {
        return;
    };
    if let SelectedFile::WorkingTree {
        path,
        list: FileList::Conflicted,
    } = &file
    {
        merge_editor::show(ui, &mut state.merge_editor, view, path);
        return;
    }
    match state.tool {
        Tool::Diff => {
            ui.weak("Diff");
        }
        Tool::Blame => blame::show(ui, &mut state.blame, view, &file),
        Tool::History => file_history::show(ui, &mut state.history, view, &file),
    }
}
