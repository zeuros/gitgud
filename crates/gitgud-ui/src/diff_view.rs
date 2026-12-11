//! The central panel while a file is selected: its diff, blame or history, or the merge editor.

pub mod blame;
pub mod file_history;
pub mod hunk_actions;
mod image_view;
mod open_in_editor;
mod text_view;

use std::sync::Arc;

use egui::{Align, Key, Layout, RichText};
use gitgud_core::repos::{Action, DiffView};
use gitgud_git::Git;
use gitgud_git::diff::{DiffSide, DiffSides, FileDiff, file_diff};

use crate::app::ViewContext;
use crate::commit_section::{FileList, SelectedFile};
use crate::loader::Loader;
use crate::{fonts, merge_editor, theme};
use image_view::{ImageSide, ImageView, format_size};
use text_view::{ShownText, TextView};

const DIFF_ICON: &str = "\u{f0ec}";
const BLAME_ICON: &str = "\u{f007}";
const HISTORY_ICON: &str = "\u{f1da}";
const SPLIT_ICON: &str = "\u{f0db}";
const INLINE_ICON: &str = "\u{f036}";
const HUNK_ICON: &str = "\u{f03a}";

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
    pub merge_editor: merge_editor::MergeEditorState,
    /// The file `tool` was chosen for: another file opens on its diff.
    tool_file: Option<SelectedFile>,
    loader: Loader<Arc<Content>>,
    /// The diff drawn, kept while a newer one loads.
    shown: Option<ShownDiff>,
    /// Counts the diffs shown: what was built from an older one is outdated.
    generation: u64,
    text_view: TextView,
    image_view: ImageView,
}

struct ShownDiff {
    file: SelectedFile,
    content: Arc<Content>,
}

/// A file's diff, ready to draw.
enum Content {
    Text { before: String, after: String },
    Image { before: ImageSide, after: ImageSide },
    Binary { before_size: u64, after_size: u64 },
    TooLarge { size: u64 },
    LfsMissing { size: u64 },
}

impl Content {
    fn prepare(file_diff: FileDiff) -> Self {
        match file_diff {
            FileDiff::Text { before, after } => Content::Text { before, after },
            FileDiff::Image { before, after } => Content::Image {
                before: image_view::decode(&before),
                after: image_view::decode(&after),
            },
            FileDiff::Binary {
                before_size,
                after_size,
            } => Content::Binary {
                before_size,
                after_size,
            },
            FileDiff::TooLarge { size } => Content::TooLarge { size },
            FileDiff::LfsMissing { size } => Content::LfsMissing { size },
        }
    }

    fn is_text(&self) -> bool {
        matches!(self, Content::Text { .. })
    }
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
        if escape_closes(ui) {
            *selected_file = None;
        }
        return;
    }
    state.merge_editor.close();
    if state.tool_file.as_ref() != Some(&file) {
        state.tool = Tool::Diff;
        state.tool_file = Some(file.clone());
    }
    let Some(repo) = view.repos.current() else {
        return;
    };
    let diff_view = repo.diff_view;
    let revision = match file {
        SelectedFile::WorkingTree { .. } => repo.revision(),
        SelectedFile::Committed(_) => 0,
    };
    let key = format!("{}\n{file:?}\n{revision}", repo.cwd().display());
    load(ui.ctx(), state, &file, repo.git(), key);

    let content = state
        .shown
        .as_ref()
        .filter(|shown| shown.file == file)
        .map(|shown| Arc::clone(&shown.content));
    if header(ui, state, view, &file, content.as_deref(), diff_view) {
        *selected_file = None;
        return;
    }

    match state.tool {
        Tool::Diff => body(ui, state, view, &file, content.as_deref(), diff_view),
        Tool::Blame => blame::show(ui, &mut state.blame, view, &file),
        Tool::History => file_history::show(ui, &mut state.history, view, &file),
    }
    hunk_actions::show_discard_confirmation(ui, view);
}

fn file_path(file: &SelectedFile) -> &str {
    match file {
        SelectedFile::WorkingTree { path, .. } => path,
        SelectedFile::Committed(file) => &file.path,
    }
}

/// Loads the diff for `key`, which changes with the file and, for a working tree file, at each refresh.
fn load(
    ctx: &egui::Context,
    state: &mut DiffViewState,
    file: &SelectedFile,
    git: Git,
    key: String,
) {
    if !state.loader.is_for(&key) {
        let path = file_path(file).to_string();
        let sides = diff_sides(file);
        state.loader.load(ctx, key, move || {
            file_diff(&git, &path, &sides)
                .map(|file_diff| Arc::new(Content::prepare(file_diff)))
                .map_err(|error| error.to_string())
        });
    }

    let Some(Ok(content)) = state.loader.result() else {
        return;
    };
    let is_new = state
        .shown
        .as_ref()
        .is_none_or(|shown| !Arc::ptr_eq(&shown.content, content));
    if is_new {
        state.shown = Some(ShownDiff {
            file: file.clone(),
            content: Arc::clone(content),
        });
        state.generation += 1;
    }
}

/// Esc closes the editor unless a popup is open or text is being typed, e.g. in the find field, which it closes.
fn escape_closes(ui: &egui::Ui) -> bool {
    // egui drops the focus as Esc's frame starts, so the find field's focus is only seen the frame before.
    let is_typing = ui.ctx().text_edit_focused();
    let id = egui::Id::NULL.with("diff view text edit focused");
    let was_typing = ui.data_mut(|data| {
        let was_typing = data.get_temp(id).unwrap_or(false);
        data.insert_temp(id, is_typing);
        was_typing
    });
    ui.input(|input| input.key_pressed(Key::Escape))
        && !is_typing
        && !was_typing
        && !egui::Popup::is_any_open(ui.ctx())
}

/// The path, the diff view and tool toggles, and the close button; returns whether it was closed.
fn header(
    ui: &mut egui::Ui,
    state: &mut DiffViewState,
    view: &mut ViewContext,
    file: &SelectedFile,
    content: Option<&Content>,
    diff_view: DiffView,
) -> bool {
    let palette = theme::palette(ui);
    let mut close = escape_closes(ui);
    egui::Frame::new()
        .fill(palette.chrome)
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(DIFF_ICON).color(palette.text_muted));
                let path = file_path(file);
                ui.add(egui::Label::new(path).truncate())
                    .on_hover_text(path);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(egui::Button::new(fonts::CLOSE).small())
                        .on_hover_text("Close (Esc)")
                        .clicked()
                    {
                        close = true;
                    }
                    let mut toggle = |ui: &mut egui::Ui, tool: Tool, label: String| {
                        if ui
                            .add(egui::Button::selectable(state.tool == tool, label).small())
                            .clicked()
                        {
                            state.tool = if state.tool == tool { Tool::Diff } else { tool };
                        }
                    };
                    toggle(ui, Tool::History, format!("{HISTORY_ICON} History"));
                    if content.is_none_or(Content::is_text) {
                        toggle(ui, Tool::Blame, format!("{BLAME_ICON} Blame"));
                    }
                    if state.tool == Tool::Diff && content.is_some_and(Content::is_text) {
                        ui.separator();
                        // Right to left: the last one first.
                        for (option, label) in [
                            (DiffView::Hunk, format!("{HUNK_ICON} Hunk")),
                            (DiffView::Inline, format!("{INLINE_ICON} Inline")),
                            (DiffView::Split, format!("{SPLIT_ICON} Split")),
                        ] {
                            if ui
                                .add(egui::Button::selectable(diff_view == option, label).small())
                                .clicked()
                                && diff_view != option
                            {
                                view.act(Action::SetDiffView(option));
                            }
                        }
                        ui.separator();
                        change_navigation(ui, &mut state.text_view);
                    }
                });
            });
        });
    close
}

/// Previous and next change buttons, by the hunk at the cursor out of all (right to left).
fn change_navigation(ui: &mut egui::Ui, text_view: &mut TextView) {
    let (current_hunk, hunk_count) = text_view.hunk_position();
    let has_hunks = hunk_count > 0;
    if ui
        .add_enabled(has_hunks, egui::Button::new(fonts::CHEVRON_DOWN).small())
        .on_hover_text("Next change (F7)")
        .clicked()
    {
        text_view.go_to_change(true);
    }
    if ui
        .add_enabled(has_hunks, egui::Button::new(fonts::CHEVRON_UP).small())
        .on_hover_text("Previous change (Shift+F7)")
        .clicked()
    {
        text_view.go_to_change(false);
    }
    ui.label(
        RichText::new(format!("{current_hunk}/{hunk_count}")).color(theme::palette(ui).text_muted),
    );
}

/// The diff, or why it isn't shown.
fn body(
    ui: &mut egui::Ui,
    state: &mut DiffViewState,
    view: &mut ViewContext,
    file: &SelectedFile,
    content: Option<&Content>,
    diff_view: DiffView,
) {
    let Some(content) = content else {
        let error = match state.loader.result() {
            Some(Err(error)) => Some(error.clone()),
            _ => None,
        };
        ui.centered_and_justified(|ui| match error {
            Some(error) => {
                ui.colored_label(theme::palette(ui).danger, error);
            }
            None => {
                ui.spinner();
            }
        });
        return;
    };
    match content {
        Content::Text { before, after } => text_view::show(
            ui,
            &mut state.text_view,
            view,
            file,
            ShownText {
                before,
                after,
                generation: state.generation,
            },
            diff_view,
        ),
        Content::Image { before, after } => {
            image_view::show(ui, &mut state.image_view, before, after, state.generation)
        }
        Content::Binary {
            before_size,
            after_size,
        } => {
            ui.centered_and_justified(|ui| {
                ui.weak(format!(
                    "Binary file ({} → {})",
                    format_size(*before_size),
                    format_size(*after_size)
                ));
            });
        }
        Content::TooLarge { size } => {
            ui.centered_and_justified(|ui| {
                ui.weak(format!(
                    "File too large to display ({})",
                    format_size(*size)
                ));
            });
        }
        Content::LfsMissing { size } => {
            ui.centered_and_justified(|ui| {
                ui.weak(format!(
                    "Stored in Git LFS, not downloaded ({})",
                    format_size(*size)
                ));
            });
        }
    }
}
