//! The text diff, in rustext's diff editor: aligned sides, changed words, syntax colors, staging by hunk or line.

use std::path::Path;

use gitgud_core::repos::DiffView;
use rustext_core::Text;
use rustext_diff::CollapseOptions;
use rustext_egui::{DiffDocument, DiffEditor, DiffViewConfig, DiffViewMode};
use rustext_syntax::SyntaxHighlighter;

use super::hunk_actions;
use super::open_in_editor::{self, Side};
use crate::app::ViewContext;
use crate::commit_section::SelectedFile;
use crate::editor::{self, EditorStyle};

/// The texts shown, and the diff generation they come from.
pub struct ShownText<'a> {
    pub before: &'a str,
    pub after: &'a str,
    pub generation: u64,
}

/// The text diff's state kept between frames.
#[derive(Default)]
pub struct TextView {
    style: EditorStyle,
    shown: Option<Shown>,
    /// The 0-based line the context menu opened on.
    right_clicked_line: Option<usize>,
}

impl TextView {
    /// Moves the cursor to the next (or previous) change, wrapping around.
    pub fn go_to_change(&mut self, forward: bool) {
        if let Some(shown) = &mut self.shown {
            shown.document.go_to_change(forward);
        }
    }

    /// The 1-based hunk at the cursor (0 when outside any) and the hunk count.
    pub fn hunk_position(&self) -> (usize, usize) {
        self.shown.as_ref().map_or((0, 0), |shown| {
            let current = shown.document.hunk_at_cursor().map_or(0, |index| index + 1);
            (current, shown.document.diff().hunks.len())
        })
    }
}

struct Shown {
    file: SelectedFile,
    generation: u64,
    document: DiffDocument,
    before_styler: SyntaxHighlighter,
    after_styler: SyntaxHighlighter,
}

/// The editor options for each of the header's views; the hunk view collapses unchanged lines.
fn diff_config(diff_view: DiffView) -> DiffViewConfig {
    let (mode, collapse_unchanged) = match diff_view {
        DiffView::Split => (DiffViewMode::SideBySide, None),
        DiffView::Inline => (DiffViewMode::Inline, None),
        DiffView::Hunk => (DiffViewMode::Inline, Some(CollapseOptions::default())),
    };
    DiffViewConfig {
        mode,
        collapse_unchanged,
        inline_below_width: 0.0,
        ..DiffViewConfig::default()
    }
}

impl TextView {
    /// The document for `text`: the same file's keeps its scroll, another opens on its first change.
    fn prepare(&mut self, working_tree_path: Option<&Path>, file: &SelectedFile, text: &ShownText) {
        if self
            .shown
            .as_ref()
            .is_some_and(|shown| shown.generation == text.generation)
        {
            return;
        }
        let (before, after) = (Text::new(text.before), Text::new(text.after));
        if let Some(shown) = &mut self.shown
            && shown.file == *file
        {
            shown.document.set_texts(before, after);
            shown.generation = text.generation;
            return;
        }

        let path = super::file_path(file);
        let settings = editor::editorconfig_settings(working_tree_path, path);
        self.style.follow_editorconfig(&settings);
        let mut document = DiffDocument::new(text.before, text.after);
        settings.apply(&mut document.old.config);
        settings.apply(&mut document.new.config);
        document.new.config.read_only = true;
        document.go_to_change(true);
        self.shown = Some(Shown {
            file: file.clone(),
            generation: text.generation,
            before_styler: self.style.highlighter(path, &before),
            after_styler: self.style.highlighter(path, &after),
            document,
        });
    }
}

pub fn show(
    ui: &mut egui::Ui,
    state: &mut TextView,
    view: &mut ViewContext,
    file: &SelectedFile,
    text: ShownText,
    diff_view: DiffView,
) {
    if state.style.update(ui)
        && let Some(shown) = &mut state.shown
    {
        shown.before_styler.set_theme(state.style.syntax_theme());
        shown.after_styler.set_theme(state.style.syntax_theme());
    }
    state.prepare(editor::working_tree_path(view), file, &text);
    let Some(shown) = &mut state.shown else {
        return;
    };

    let config = diff_config(diff_view);
    let labels = hunk_actions::labels(file);
    let response = DiffEditor::new(
        &mut shown.document,
        &config,
        &state.style.view_config,
        &state.style.theme,
        &state.style.keymap,
    )
    .stylers(&mut shown.before_styler, &mut shown.after_styler)
    .hunk_actions(labels)
    .show(ui);

    if let Some(action) = response.hunk_action {
        hunk_actions::on_hunk_action(ui, view, file, &shown.document, action);
    }
    let sides = response
        .old
        .iter()
        .map(|old| (old, Side::Old))
        .chain([(&response.new, Side::New)]);
    for (side_response, side) in sides {
        if side_response.response.secondary_clicked() {
            state.right_clicked_line = open_in_editor::hovered_line(side_response.hovered.as_ref());
        }
        let line = state.right_clicked_line;
        side_response.response.context_menu(|ui| {
            open_in_editor::menu_item(ui, view, file, &shown.document, side, line);
            hunk_actions::context_menu(ui, view, file, &shown.document);
        });
    }
}

#[cfg(test)]
mod tests;
