//! The log: a virtualized table of commits with the graph, and its search.

mod chips;
mod columns;
mod fixup_picker;
pub(crate) mod graph;
mod header;
mod keyboard_menu;
pub mod menu;
mod older_matches;
mod rows;
mod search;
mod search_bar;
mod selection;

use std::collections::HashSet;
use std::path::PathBuf;

use egui::scroll_area::ScrollAreaOutput;
use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align2, Color32, CursorIcon, EventFilter, FontId, Id, Key, KeyboardShortcut, Modifiers, Order,
    Painter, Rect, ScrollArea, Sense, Stroke, Vec2, pos2, vec2,
};
use gitgud_core::repos::{Action, INDEX_ROW_SHA, Repo};
use gitgud_git::commit::Commit;
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::app::{UiAction, ViewContext};
use crate::fonts;
use crate::theme::{self, Palette};
use columns::{COLUMNS, Column};
use gitgud_core::graph::GraphLayout;
use graph::ROW_HEIGHT;
use rows::show_rows;
use search::LogSearch;
use search_bar::{SearchBar, show_open_search_bar, update_search};
use selection::{RowSelection, SelectModifiers};

const HEADER_HEIGHT: f32 = 28.0;
const RESIZE_HANDLE_WIDTH: f32 = 8.0;
const CELL_PADDING: f32 = 8.0;
const DATE_FORMAT: &str = "%-d/%-m/%Y @ %H:%M";
/// Rows a search doesn't match.
const DIMMED_ALPHA: f32 = 0.3;
const SEARCH_ICON: &str = "\u{f002}";
const CLOSE: &str = "\u{f00d}";

/// A column edge being dragged.
struct ColumnResize {
    column: usize,
    start_widths: Vec<f32>,
    dx: f32,
}

/// The view's state kept between frames.
pub struct LogTable {
    column_shares: Vec<f32>,
    column_resize: Option<ColumnResize>,
    /// The repository drawn last: another one restores its scroll position and resets the selection anchor.
    shown_repo_id: Option<PathBuf>,
    scroll_restored: bool,
    scroll_request: Option<f32>,
    scroll_offset: f32,
    viewport_height: f32,
    /// The selection last seen: one changed elsewhere, as by the left panel, scrolls to its commit.
    shown_selection: Vec<String>,
    reveal_row: Option<usize>,
    selection_anchor: Option<usize>,
    selection_range_end: Option<usize>,
    search_bar: Option<SearchBar>,
}

impl LogTable {
    pub fn column_shares(&self) -> &[f32] {
        &self.column_shares
    }

    /// Shares saved for another set of columns are dropped.
    pub fn restore_column_shares(&mut self, shares: Option<&[f32]>) {
        if let Some(shares) = shares
            && shares.len() == self.column_shares.len()
        {
            self.column_shares = shares.to_vec();
        }
    }
}

impl Default for LogTable {
    fn default() -> Self {
        Self {
            column_shares: columns::default_shares(),
            column_resize: None,
            shown_repo_id: None,
            scroll_restored: false,
            scroll_request: None,
            scroll_offset: 0.0,
            viewport_height: 0.0,
            shown_selection: Vec::new(),
            reveal_row: None,
            selection_anchor: None,
            selection_range_end: None,
            search_bar: None,
        }
    }
}

/// The scroll offset that shows all of `row`, or `None` when it's already in the viewport.
fn offset_to_show_row(row: usize, scroll_offset: f32, viewport_height: f32) -> Option<f32> {
    let top = row as f32 * ROW_HEIGHT;
    let bottom = top + ROW_HEIGHT;
    if top < scroll_offset {
        Some(top)
    } else if bottom > scroll_offset + viewport_height {
        Some((bottom - viewport_height).max(0.0))
    } else {
        None
    }
}

/// The first selected row, when it's out of the viewport.
fn row_to_reveal(
    row_keys: &[&str],
    selected_shas: &[String],
    scroll_offset: f32,
    viewport_height: f32,
) -> Option<usize> {
    let row = row_keys
        .iter()
        .position(|key| selected_shas.iter().any(|sha| sha == key))?;
    offset_to_show_row(row, scroll_offset, viewport_height).map(|_| row)
}

/// The first commit's row: under the working tree's row, shown only while the working tree has changes, as in 2.x.
fn first_commit_row(repo: &Repo) -> usize {
    usize::from(repo.data().work_dir_status.has_changes())
}

/// The commit drawn at `row`; `None` for the working tree's row.
fn commit_at_row(commits: &[Commit], first_commit_row: usize, row: usize) -> Option<&Commit> {
    row.checked_sub(first_commit_row)
        .and_then(|index| commits.get(index))
}

/// The message shown for `commit`: its stash's when it is a stash's index commit.
fn row_message<'a>(repo: &'a Repo, commit: &'a Commit) -> &'a str {
    repo.stash_shown_at(&commit.sha)
        .map_or(commit.summary.as_str(), |stash| stash.summary.as_str())
}

/// Each row's sha: the working tree's row when shown, then the commits.
fn row_keys(repo: &Repo) -> Vec<&str> {
    let working_tree_row = (first_commit_row(repo) == 1).then_some(INDEX_ROW_SHA);
    working_tree_row
        .into_iter()
        .chain(repo.data().logs.iter().map(|commit| commit.sha.as_str()))
        .collect()
}

/// One line of text in `cell`, cut with an ellipsis when it doesn't fit.
fn cell_text(painter: &Painter, cell: Rect, text: &str, font: FontId, color: Color32) {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = TextWrapping::truncate_at_width((cell.width() - 2.0 * CELL_PADDING).max(0.0));
    let galley = painter.layout_job(job);
    let top = cell.center().y - galley.size().y / 2.0;
    painter.galley(pos2(cell.left() + CELL_PADDING, top), galley, color);
}

/// The sha of `row`: its commit's, else the working tree's row's.
fn row_sha(repo: &Repo, row: usize) -> &str {
    commit_at_row(&repo.data().logs, first_commit_row(repo), row)
        .map_or(INDEX_ROW_SHA, |commit| commit.sha.as_str())
}

fn selected_shas(repo: &Repo) -> HashSet<&str> {
    repo.selected_commit_shas
        .iter()
        .map(String::as_str)
        .collect()
}

pub fn show(ui: &mut egui::Ui, state: &mut LogTable, view: &mut ViewContext) {
    let Some(repo) = view.repos.current() else {
        return;
    };
    let table_id = ui.make_persistent_id("log_table");
    follow_repo(state, repo);
    if repo.selected_commit_shas != state.shown_selection {
        state.shown_selection = repo.selected_commit_shas.clone();
        state.reveal_row = row_to_reveal(
            &row_keys(repo),
            &repo.selected_commit_shas,
            state.scroll_offset,
            state.viewport_height,
        );
    }
    update_search(ui, state, repo);

    let widths = column_widths(ui, state);
    header::show_header(ui, state, &widths, table_id, theme::palette(ui));
    let output = show_rows(ui, state, repo, &widths, table_id, view);
    save_scroll_position(state, repo, &output, view);
    if repo.data().logs.is_empty() && !view.is_refreshing {
        ui.painter().text(
            output.inner_rect.center(),
            Align2::CENTER_CENTER,
            "The quest log is blank: every legend starts with a first commit",
            FontId::proportional(16.0),
            theme::palette(ui).text_muted,
        );
    }

    let table_response = ui.interact(
        output.inner_rect,
        table_id,
        Sense::focusable_noninteractive(),
    );
    let selection = RowSelection {
        keys: repo.selected_commit_shas.clone(),
        anchor: state.selection_anchor,
        range_end: state.selection_range_end,
    };
    let mut new_selection = None;
    if fixup_picker::is_picking(repo, view) {
        fixup_picker::show_banner(ui, output.inner_rect, theme::palette(ui), view);
        if let Some((row, _)) = output.inner
            && let Some(commit) = commit_at_row(&repo.data().logs, first_commit_row(repo), row)
        {
            fixup_picker::pick(ui.ctx(), repo, commit, view);
        }
    } else {
        new_selection = output.inner.map(|(row, modifiers)| {
            table_response.request_focus();
            selection::select_row(&row_keys(repo), &selection, row, modifiers)
        });
    }
    if new_selection.is_none() {
        new_selection = keyboard_selection(ui, state, repo, table_id, &selection);
    }
    let search_field_id = table_id.with("search_field");
    if let Some(selection) = show_open_search_bar(
        ui,
        state,
        repo,
        output.inner_rect,
        &table_response,
        search_field_id,
    ) {
        new_selection = Some(selection);
    }
    let load_requested = state.search_bar.as_mut();
    if let Some(committer_date_seconds) =
        load_requested.and_then(|bar| bar.older.load_requested.take())
    {
        view.actions.push(UiAction::ExtendLog {
            committer_date_seconds,
        });
    }
    keyboard_menu::request_on_shortcut(ui, table_response.has_focus());
    if new_selection.is_none() && table_response.has_focus() {
        menu::selection_shortcuts(ui, repo, view);
    }

    if let Some(selection) = new_selection {
        state.selection_anchor = selection.anchor;
        state.selection_range_end = selection.range_end;
        if selection.keys != repo.selected_commit_shas {
            state.shown_selection = selection.keys.clone();
            view.act(Action::SelectCommits(selection.keys));
        }
    }
    if state.scroll_request.is_some() {
        ui.ctx().request_repaint();
    }
}

/// Another repository shown resets the selection anchor and the search, and restores its scroll position.
fn follow_repo(state: &mut LogTable, repo: &Repo) {
    if state.shown_repo_id.as_ref() != Some(&repo.id) {
        state.shown_repo_id = Some(repo.id.clone());
        state.shown_selection = repo.selected_commit_shas.clone();
        state.scroll_restored = false;
        state.selection_anchor = None;
        state.selection_range_end = None;
        state.search_bar = None;
    }
    // Once the log is loaded, or its offset would be clamped to the top
    if !state.scroll_restored && (repo.start_commit == 0 || !repo.data().logs.is_empty()) {
        state.scroll_request = Some(repo.start_commit as f32 * ROW_HEIGHT);
        state.scroll_restored = true;
    }
}

fn column_widths(ui: &egui::Ui, state: &LogTable) -> Vec<f32> {
    let min_widths = columns::min_widths();
    match &state.column_resize {
        Some(resize) => {
            columns::resize_columns(&resize.start_widths, resize.column, resize.dx, &min_widths)
        }
        None => columns::fit_column_widths(ui.available_width(), &state.column_shares, &min_widths),
    }
}

/// Keeps the first visible row in the repository, to restore it on the next run.
fn save_scroll_position<T>(
    state: &mut LogTable,
    repo: &Repo,
    output: &ScrollAreaOutput<T>,
    view: &mut ViewContext,
) {
    state.scroll_offset = output.state.clamped_offset().y;
    state.viewport_height = output.inner_rect.height();
    let first_visible_row = (output.state.clamped_offset().y / ROW_HEIGHT).floor() as usize;
    if state.scroll_restored
        && state.scroll_request.is_none()
        && first_visible_row != repo.start_commit
    {
        view.act(Action::ScrollLog {
            start_commit: first_visible_row,
        });
    }
}

/// Arrows, pages, Home / End and Ctrl+A move the selection while the table has the keyboard; Esc closes the search.
fn keyboard_selection(
    ui: &egui::Ui,
    state: &mut LogTable,
    repo: &Repo,
    table_id: Id,
    selection: &RowSelection,
) -> Option<RowSelection> {
    let has_keyboard = ui.memory(|memory| memory.has_focus(table_id) || memory.focused().is_none());
    if ui.memory(|memory| memory.has_focus(table_id)) {
        let filter = EventFilter {
            vertical_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|memory| memory.set_focus_lock_filter(table_id, filter));
    }
    if !has_keyboard {
        return None;
    }
    {
        let page = ((state.viewport_height / ROW_HEIGHT) as isize - 1).max(1);
        let select_all = KeyboardShortcut::new(Modifiers::COMMAND, Key::A);
        let (delta, shift, all) = ui.input_mut(|input| {
            let delta = [
                (Key::ArrowUp, -1),
                (Key::ArrowDown, 1),
                (Key::PageUp, -page),
                (Key::PageDown, page),
                (Key::Home, isize::MIN),
                (Key::End, isize::MAX),
            ]
            .into_iter()
            .find(|(key, _)| input.key_pressed(*key))
            .map(|(_, delta)| delta);
            (
                delta,
                input.modifiers.shift,
                input.consume_shortcut(&select_all),
            )
        });
        if let Some(delta) = delta {
            let moved = selection::move_selection(&row_keys(repo), selection, delta, shift);
            if let Some(row) = moved.range_end {
                state.scroll_request =
                    offset_to_show_row(row, state.scroll_offset, state.viewport_height);
            }
            return Some(moved);
        }
        if all {
            return Some(selection::select_all(&row_keys(repo)));
        }
        if state.search_bar.is_some() && ui.input(|input| input.key_pressed(Key::Escape)) {
            state.search_bar = None;
        }
    }
    None
}

#[cfg(test)]
mod tests;
