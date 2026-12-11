//! Who last changed each line of the selected file.

use egui::{Align2, Color32, CursorIcon, FontId, Rect, RichText, Sense, UiBuilder, pos2, vec2};
use gitgud_core::repos::{Action, Repo};
use gitgud_git::commit::{FileStatus, short};
use gitgud_git::file_history::{Blame, BlameCommit, blame, starts_blame_block};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use rustext_core::{EditingConfig, EditorState};
use rustext_egui::CodeEditor;
use rustext_egui::code_editor::{EditorView, MouseTarget};
use rustext_syntax::SyntaxHighlighter;
use rustext_workspace::EditorconfigSettings;

use crate::app::ViewContext;
use crate::commit_section::SelectedFile;
use crate::editor::{self, EditorStyle};
use crate::loader::Loader;
use crate::theme;
use crate::toasts::Toast;

const AUTHOR_WIDTH: usize = 14;
/// `abc123 2026-01-31 Author name` left of the editor.
const LABEL_WIDTH: usize = 6 + 1 + 10 + 1 + AUTHOR_WIDTH;
const GUTTER_PADDING: f32 = 6.0;
/// How opaque the gutter of the newest and oldest commits is.
const NEWEST_ALPHA: f32 = 0.45;
const OLDEST_ALPHA: f32 = 0.06;

#[derive(Default)]
pub struct BlameView {
    blame: Loader<Blame>,
    /// The commit of the line under the pointer, from the last frame.
    hovered_sha: Option<String>,
    /// The blamed text in a read-only editor, dropped when another blame loads.
    editor: Option<BlameEditor>,
    style: EditorStyle,
}

struct BlameEditor {
    state: EditorState,
    view: EditorView,
    styler: SyntaxHighlighter,
}

impl BlameEditor {
    fn new(
        path: &str,
        blame: &Blame,
        style: &EditorStyle,
        settings: &EditorconfigSettings,
    ) -> Self {
        let text: Vec<&str> = blame.lines.iter().map(|line| line.text.as_str()).collect();
        let read_only = EditingConfig {
            read_only: true,
            ..EditingConfig::default()
        };
        let mut state = EditorState::new(&text.join("\n")).with_config(read_only);
        settings.apply(&mut state.config);
        let styler = style.highlighter(path, state.text());
        Self {
            state,
            view: EditorView::default(),
            styler,
        }
    }
}

/// What to blame: the path and revision. A deleted file is blamed as it was before;
/// working-tree files as they are on disk.
fn blame_target(file: &SelectedFile) -> (&str, Option<String>) {
    match file {
        SelectedFile::WorkingTree { path, .. } => (path, None),
        SelectedFile::Committed(file) if file.status == FileStatus::Deleted => {
            (&file.path, Some(format!("{}^", file.commitish)))
        }
        SelectedFile::Committed(file) => (&file.path, Some(file.commitish.clone())),
    }
}

pub(super) fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn iso_date(date_seconds: i64) -> String {
    Timestamp::from_second(date_seconds)
        .map(|timestamp| {
            timestamp
                .to_zoned_datetime(TimeZone::system())
                .strftime("%Y-%m-%d")
                .to_string()
        })
        .unwrap_or_default()
}

/// The gutter's label at the start of a block.
fn blame_label(commit: &BlameCommit, date: &str) -> String {
    if commit.committed {
        let author: String = commit.author.chars().take(AUTHOR_WIDTH).collect();
        format!("{} {date} {author}", short(&commit.sha))
    } else {
        "Not committed yet".to_string()
    }
}

/// Where `date_seconds` falls between the oldest and newest commits: 0 for the oldest, 1 for the newest.
fn age_fraction(date_seconds: i64, (oldest, newest): (i64, i64)) -> f32 {
    if newest <= oldest {
        return 1.0;
    }
    (date_seconds - oldest) as f32 / (newest - oldest) as f32
}

/// The dates of the oldest and newest committed lines.
fn date_range(blame: &Blame) -> (i64, i64) {
    let dates = blame
        .commits
        .values()
        .filter(|commit| commit.committed)
        .map(|commit| commit.date_seconds);
    let oldest = dates.clone().min().unwrap_or_default();
    (oldest, dates.max().unwrap_or_default())
}

/// Newer commits get a stronger tint; lines not committed yet the warning color.
fn gutter_color(commit: &BlameCommit, range: (i64, i64), palette: &theme::Palette) -> Color32 {
    if !commit.committed {
        return palette.warning.gamma_multiply(NEWEST_ALPHA);
    }
    let fraction = age_fraction(commit.date_seconds, range);
    palette
        .primary
        .gamma_multiply(OLDEST_ALPHA + (NEWEST_ALPHA - OLDEST_ALPHA) * fraction)
}

fn load(ctx: &egui::Context, state: &mut BlameView, repo: &Repo, file: &SelectedFile) {
    let (path, revision) = blame_target(file);
    let working_tree_revision = match file {
        SelectedFile::WorkingTree { .. } => repo.revision().to_string(),
        SelectedFile::Committed(_) => String::new(),
    };
    let key = format!(
        "{}\0{path}\0{}\0{working_tree_revision}",
        repo.cwd().display(),
        revision.as_deref().unwrap_or_default(),
    );
    if state.blame.is_for(&key) {
        return;
    }
    let git = repo.git();
    let path = path.to_string();
    state.editor = None;
    state.blame.load(ctx, key, move || {
        blame(&git, &path, revision.as_deref()).map_err(|error| error.to_string())
    });
}

pub fn show(ui: &mut egui::Ui, state: &mut BlameView, view: &mut ViewContext, file: &SelectedFile) {
    let repos = view.repos;
    let Some(repo) = repos.current() else {
        return;
    };
    load(ui.ctx(), state, repo, file);
    let palette = theme::palette(ui);
    let (path, _) = blame_target(file);

    let blame = match state.blame.result() {
        None => {
            ui.add(egui::Spinner::new());
            return;
        }
        Some(Err(error)) => {
            ui.label(
                RichText::new(format!(
                    "{} can't be blamed: git doesn't track it there",
                    file_name(path)
                ))
                .color(palette.warning),
            );
            ui.weak(error);
            return;
        }
        Some(Ok(blame)) => blame,
    };

    ui.horizontal(|ui| {
        ui.strong(format!("Blame of {}", file_name(path)));
        let hovered = state
            .hovered_sha
            .as_ref()
            .and_then(|sha| blame.commits.get(sha));
        if let Some(commit) = hovered {
            let text = if commit.committed {
                format!(
                    "{} {} — {}, {}",
                    short(&commit.sha),
                    commit.summary,
                    commit.author,
                    iso_date(commit.date_seconds)
                )
            } else {
                "Not committed yet".to_string()
            };
            ui.add(egui::Label::new(RichText::new(text).color(palette.text_muted)).truncate());
        }
    });
    ui.separator();

    let theme_changed = state.style.update(ui);
    if state.editor.is_none() {
        let settings = editor::editorconfig_settings(editor::working_tree_path(view), path);
        state.style.follow_editorconfig(&settings);
        state.editor = Some(BlameEditor::new(path, blame, &state.style, &settings));
    }
    let editor = state.editor.as_mut().expect("created above");
    if theme_changed {
        editor.styler.set_theme(state.style.syntax_theme());
    }
    let clicked = show_lines(
        ui,
        blame,
        editor,
        &state.style,
        &mut state.hovered_sha,
        palette,
    );
    if let Some(sha) = clicked {
        select_in_log(view, repo, sha);
    }
}

/// Selects the commit in the log, or tells it isn't loaded there.
pub(super) fn select_in_log(view: &mut ViewContext, repo: &Repo, sha: String) {
    if repo.log_index_of(&sha).is_some() {
        view.act(Action::SelectCommits(vec![sha]));
    } else {
        view.toasts.push(Toast::info(format!(
            "{} isn't in the log shown",
            short(&sha)
        )));
    }
}

/// The line at screen height `y` in the editor, from its last frame.
fn line_at(editor: &BlameEditor, y: f32) -> Option<usize> {
    let geometry = editor.view.geometry()?;
    let offset = y - geometry.row_top(0);
    (offset >= 0.0).then(|| (offset / geometry.row_height) as usize)
}

/// Draws the blame gutter left of the editor; returns the committed commit whose gutter was clicked.
fn show_lines(
    ui: &mut egui::Ui,
    blame: &Blame,
    editor: &mut BlameEditor,
    style: &EditorStyle,
    hovered_sha: &mut Option<String>,
    palette: &theme::Palette,
) -> Option<String> {
    let font = FontId::monospace(style.view_config.font_size);
    let char_width = ui
        .painter()
        .layout_no_wrap("0".into(), font.clone(), palette.text)
        .size()
        .x;
    let gutter_width = LABEL_WIDTH as f32 * char_width + 2.0 * GUTTER_PADDING;
    let rect = ui.available_rect_before_wrap();
    let gutter_rect = Rect::from_min_max(rect.min, pos2(rect.left() + gutter_width, rect.bottom()));
    let editor_rect = Rect::from_min_max(pos2(gutter_rect.right(), rect.top()), rect.max);
    let gutter_response = ui
        .interact(
            gutter_rect,
            ui.scope_id().with("blame-gutter"),
            Sense::click(),
        )
        .on_hover_cursor(CursorIcon::PointingHand);
    if gutter_response.hovered() {
        // The wheel over the gutter scrolls the editor.
        let delta = ui.input(|input| input.smooth_scroll_delta.y);
        editor.view.scroll_offset.y = (editor.view.scroll_offset.y - delta).max(0.0);
    }

    let response = ui
        .scope_builder(UiBuilder::new().max_rect(editor_rect), |ui| {
            CodeEditor::new(
                &mut editor.state,
                &mut editor.view,
                &style.view_config,
                &style.theme,
                &style.keymap,
            )
            .styler(&mut editor.styler)
            .id_salt("blame")
            .show(ui)
        })
        .inner;
    ui.advance_cursor_after_rect(rect);

    let geometry = editor.view.geometry()?;
    let painter = ui.painter_at(gutter_rect);
    let range = date_range(blame);
    let first_line = line_at(editor, gutter_rect.top()).unwrap_or_default();
    let last_line = line_at(editor, gutter_rect.bottom()).unwrap_or_default();
    for index in first_line..=last_line.min(blame.lines.len().saturating_sub(1)) {
        let Some(commit) = blame.commits.get(&blame.lines[index].sha) else {
            continue;
        };
        let top = geometry.row_top(index);
        let row_rect = Rect::from_min_size(
            pos2(gutter_rect.left(), top),
            vec2(gutter_width, geometry.row_height),
        );
        painter.rect_filled(row_rect, 0.0, gutter_color(commit, range, palette));
        if starts_blame_block(blame, index) {
            if index > 0 {
                painter.hline(row_rect.x_range(), top, (1.0, palette.separator));
            }
            painter.text(
                pos2(row_rect.left() + GUTTER_PADDING, row_rect.center().y),
                Align2::LEFT_CENTER,
                blame_label(commit, &iso_date(commit.date_seconds)),
                font.clone(),
                palette.text_muted,
            );
        }
    }

    let pointer_line = |pointer_response: &egui::Response| {
        pointer_response
            .hover_pos()
            .and_then(|position| line_at(editor, position.y))
            .and_then(|line| blame.lines.get(line))
    };
    let hovered_line = match response.hovered {
        Some(MouseTarget::Text { position } | MouseTarget::Empty { position }) => {
            blame.lines.get(position.line)
        }
        Some(MouseTarget::LineNumber { line }) => blame.lines.get(line),
        _ => pointer_line(&gutter_response),
    };
    *hovered_sha = hovered_line.map(|line| line.sha.clone());

    let clicked_line = gutter_response
        .clicked()
        .then(|| pointer_line(&gutter_response))
        .flatten()?;
    blame
        .commits
        .get(&clicked_line.sha)
        .is_some_and(|commit| commit.committed)
        .then(|| clicked_line.sha.clone())
}

#[cfg(test)]
mod tests;
