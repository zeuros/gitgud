//! The log: a virtualized table of commits with the graph, and its search.

mod chips;
mod columns;
mod graph;
pub mod menu;
mod search;
mod selection;

use std::collections::HashSet;
use std::path::PathBuf;

use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align2, Color32, CursorIcon, EventFilter, FontId, Id, Key, KeyboardShortcut, Modifiers, Order,
    Painter, Rect, ScrollArea, Sense, Stroke, Vec2, pos2, vec2,
};
use gitgud_core::repos::{Action, INDEX_ROW_SHA, Repo};
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::app::ViewContext;
use crate::theme::{self, Palette};
use columns::{COLUMNS, Column};
use graph::{GraphCache, ROW_HEIGHT};
use search::LogSearch;
use selection::{RowSelection, SelectModifiers};

const HEADER_HEIGHT: f32 = 28.0;
const RESIZE_HANDLE_WIDTH: f32 = 8.0;
const CELL_PADDING: f32 = 8.0;
const DATE_FORMAT: &str = "%-d/%-m/%Y @ %H:%M";
/// Rows a search doesn't match.
const DIMMED_ALPHA: f32 = 0.3;
const SEARCH_ICON: &str = "\u{f002}";
const CHEVRON_UP: &str = "\u{f077}";
const CHEVRON_DOWN: &str = "\u{f078}";
const CLOSE: &str = "\u{f00d}";

/// A column edge being dragged.
struct ColumnResize {
    column: usize,
    start_widths: Vec<f32>,
    dx: f32,
}

/// The search field over the table, open from Ctrl+F to Esc.
#[derive(Default)]
struct SearchBar {
    query: String,
    search: LogSearch,
    /// The repository, revision and query `search` was made with.
    searched_key: Option<(PathBuf, u64, String)>,
    focus_requested: bool,
}

/// The view's state kept between frames.
pub struct LogTable {
    column_shares: Vec<f32>,
    column_resize: Option<ColumnResize>,
    graph: GraphCache,
    /// The repository drawn last: another one restores its scroll position and resets the selection anchor.
    shown_repo_id: Option<PathBuf>,
    scroll_restored: bool,
    scroll_request: Option<f32>,
    scroll_offset: f32,
    viewport_height: f32,
    selection_anchor: Option<usize>,
    selection_range_end: Option<usize>,
    search_bar: Option<SearchBar>,
}

impl Default for LogTable {
    fn default() -> Self {
        Self {
            column_shares: columns::default_shares(),
            column_resize: None,
            graph: GraphCache::default(),
            shown_repo_id: None,
            scroll_restored: false,
            scroll_request: None,
            scroll_offset: 0.0,
            viewport_height: 0.0,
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

/// Each row's sha: the working tree's row, then the commits.
fn row_keys(repo: &Repo) -> Vec<&str> {
    std::iter::once(INDEX_ROW_SHA)
        .chain(repo.data().logs.iter().map(|commit| commit.sha.as_str()))
        .collect()
}

fn format_date(seconds: i64, time_zone: &TimeZone) -> String {
    Timestamp::from_second(seconds)
        .map(|timestamp| {
            timestamp
                .to_zoned_datetime(time_zone.clone())
                .strftime(DATE_FORMAT)
                .to_string()
        })
        .unwrap_or_default()
}

/// One line of text in `cell`, cut with an ellipsis when it doesn't fit.
fn cell_text(painter: &Painter, cell: Rect, text: &str, font: FontId, color: Color32) {
    let mut job = LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = TextWrapping::truncate_at_width((cell.width() - 2.0 * CELL_PADDING).max(0.0));
    let galley = painter.layout_job(job);
    let top = cell.center().y - galley.size().y / 2.0;
    painter.galley(pos2(cell.left() + CELL_PADDING, top), galley, color);
}

pub fn show(ui: &mut egui::Ui, state: &mut LogTable, view: &mut ViewContext) {
    let Some(repo) = view.repos.current() else {
        return;
    };
    let palette = theme::palette(ui);
    let dark = ui.visuals().dark_mode;
    let commits = &repo.data().logs;
    let row_count = commits.len() + 1;
    let table_id = ui.make_persistent_id("log_table");
    let search_field_id = table_id.with("search_field");

    if state.shown_repo_id.as_ref() != Some(&repo.id) {
        state.shown_repo_id = Some(repo.id.clone());
        state.scroll_restored = false;
        state.selection_anchor = None;
        state.selection_range_end = None;
        state.search_bar = None;
    }
    // Once the log is loaded, or its offset would be clamped to the top
    if !state.scroll_restored && (repo.start_commit == 0 || !commits.is_empty()) {
        state.scroll_request = Some(repo.start_commit as f32 * ROW_HEIGHT);
        state.scroll_restored = true;
    }

    let find = KeyboardShortcut::new(Modifiers::COMMAND, Key::F);
    if ui.input_mut(|input| input.consume_shortcut(&find)) {
        state
            .search_bar
            .get_or_insert_with(SearchBar::default)
            .focus_requested = true;
    }
    if let Some(bar) = &mut state.search_bar {
        let key = (repo.id.clone(), repo.revision(), bar.query.clone());
        if bar.searched_key.as_ref() != Some(&key) {
            let query_changed = bar.search.query != bar.query;
            bar.search.search(&bar.query, commits, 1);
            bar.searched_key = Some(key);
            if let Some(&row) = bar.search.matches.first().filter(|_| query_changed) {
                state.scroll_request =
                    offset_to_show_row(row, state.scroll_offset, state.viewport_height)
                        .or(state.scroll_request);
            }
        }
    }

    let min_widths = columns::min_widths();
    let widths = match &state.column_resize {
        Some(resize) => {
            columns::resize_columns(&resize.start_widths, resize.column, resize.dx, &min_widths)
        }
        None => columns::fit_column_widths(ui.available_width(), &state.column_shares, &min_widths),
    };
    show_header(ui, state, &widths, table_id, palette);

    let layout = state.graph.layout_for(repo);
    let selected_shas: HashSet<&str> = repo
        .selected_commit_shas
        .iter()
        .map(String::as_str)
        .collect();
    let search = state.search_bar.as_ref().map(|bar| &bar.search);
    let time_zone = TimeZone::system();
    let mut scroll_area = ScrollArea::vertical()
        .id_salt(table_id.with("rows"))
        .auto_shrink(false);
    if let Some(offset) = state.scroll_request.take() {
        scroll_area = scroll_area.vertical_scroll_offset(offset);
    }

    let output = ui
        .scope(|ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            scroll_area.show_rows(ui, ROW_HEIGHT, row_count, |ui, rows| {
                let log_top = ui.max_rect().top() - rows.start as f32 * ROW_HEIGHT;
                let left = ui.max_rect().left();
                let row_width = widths.iter().sum::<f32>().max(ui.available_width());
                let mut column_left = left;
                let column_x: Vec<(f32, f32)> = widths
                    .iter()
                    .map(|&width| {
                        let x = (column_left, column_left + width);
                        column_left += width;
                        x
                    })
                    .collect();
                let cell = |rect: Rect, column: Column| {
                    let (left, right) =
                        column_x[COLUMNS.iter().position(|&c| c == column).unwrap_or(0)];
                    Rect::from_x_y_ranges(left..=right, rect.y_range())
                };

                let mut clicked = None;
                for row in rows.clone() {
                    let sha = if row == 0 {
                        INDEX_ROW_SHA
                    } else {
                        commits[row - 1].sha.as_str()
                    };
                    let sense = if crate::drag_drop::is_log_drag_source(repo, sha) {
                        Sense::click_and_drag()
                    } else {
                        Sense::click()
                    };
                    let (rect, response) =
                        ui.allocate_exact_size(vec2(row_width, ROW_HEIGHT), sense);
                    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
                    if selected_shas.contains(sha) {
                        painter.rect_filled(rect, 0.0, palette.row_selected);
                    } else if response.hovered() {
                        painter.rect_filled(rect, 0.0, palette.row_hover);
                    }
                    let dimmed = search.is_some_and(|search| search.is_dimmed(row));
                    let fade = |color: Color32| {
                        if dimmed {
                            color.gamma_multiply(DIMMED_ALPHA)
                        } else {
                            color
                        }
                    };
                    show_row_cells(&painter, repo, row, rect, &cell, &time_zone, palette, &fade);

                    let lane = layout.rows.get(row).map_or(0, |graph_row| graph_row.lane);
                    let chips_cell = cell(rect, Column::Chips);
                    let chips_hovered = response
                        .hover_pos()
                        .is_some_and(|pos| chips_cell.contains(pos));
                    let row_chips = if row == 0 {
                        Vec::new()
                    } else {
                        chips::chips_at(repo, sha)
                    };
                    chips::draw(
                        ui,
                        chips_cell,
                        &row_chips,
                        repo,
                        graph::lane_color(lane, dark),
                        palette,
                        chips_hovered,
                    );

                    menu::commit_menu(&response, repo, sha, view);
                    crate::drag_drop::log_row(ui, &response, repo, sha, view);
                    if response.clicked() {
                        let modifiers = ui.input(|input| input.modifiers);
                        clicked = Some((
                            row,
                            SelectModifiers {
                                ctrl: modifiers.command,
                                shift: modifiers.shift,
                            },
                        ));
                    }
                }

                let (graph_left, graph_right) = column_x[1];
                let graph_rect =
                    Rect::from_x_y_ranges(graph_left..=graph_right, ui.clip_rect().y_range());
                let graph_painter = ui
                    .painter()
                    .with_clip_rect(graph_rect.intersect(ui.clip_rect()));
                graph::draw(
                    &graph_painter,
                    pos2(graph_left, log_top),
                    layout,
                    rows,
                    commits,
                    dark,
                    palette.background,
                );
                clicked
            })
        })
        .inner;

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
    if commits.is_empty() && !view.is_refreshing {
        ui.painter().text(
            output.inner_rect.center(),
            Align2::CENTER_CENTER,
            "The quest log is blank: every legend starts with a first commit",
            FontId::proportional(16.0),
            palette.text_muted,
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
    if let Some((row, modifiers)) = output.inner {
        table_response.request_focus();
        new_selection = Some(selection::select_row(
            &row_keys(repo),
            &selection,
            row,
            modifiers,
        ));
    }

    let has_keyboard = ui.memory(|memory| memory.has_focus(table_id) || memory.focused().is_none());
    if ui.memory(|memory| memory.has_focus(table_id)) {
        let filter = EventFilter {
            vertical_arrows: true,
            ..EventFilter::default()
        };
        ui.memory_mut(|memory| memory.set_focus_lock_filter(table_id, filter));
    }
    if has_keyboard && new_selection.is_none() {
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
            let moved = selection::move_selection(&row_keys(repo), &selection, delta, shift);
            if let Some(row) = moved.range_end {
                state.scroll_request =
                    offset_to_show_row(row, state.scroll_offset, state.viewport_height);
            }
            new_selection = Some(moved);
        } else if all {
            new_selection = Some(selection::select_all(&row_keys(repo)));
        }
        if state.search_bar.is_some() && ui.input(|input| input.key_pressed(Key::Escape)) {
            state.search_bar = None;
        }
    }

    if let Some(bar) = &mut state.search_bar {
        let step = show_search_bar(ui, bar, output.inner_rect, search_field_id);
        match step {
            Some(SearchStep::Close) => {
                state.search_bar = None;
                table_response.request_focus();
            }
            Some(SearchStep::Go(step)) => {
                let is_selected = |row: usize| {
                    let sha = if row == 0 {
                        INDEX_ROW_SHA
                    } else {
                        commits[row - 1].sha.as_str()
                    };
                    selected_shas.contains(sha)
                };
                if let Some(row) = bar.search.go_to_match(step, is_selected) {
                    let sha = if row == 0 {
                        INDEX_ROW_SHA
                    } else {
                        commits[row - 1].sha.as_str()
                    };
                    new_selection = Some(RowSelection {
                        keys: vec![sha.to_string()],
                        anchor: Some(row),
                        range_end: Some(row),
                    });
                    state.scroll_request =
                        offset_to_show_row(row, state.scroll_offset, state.viewport_height);
                }
            }
            None => {}
        }
    }

    if let Some(selection) = new_selection {
        state.selection_anchor = selection.anchor;
        state.selection_range_end = selection.range_end;
        if selection.keys != repo.selected_commit_shas {
            view.act(Action::SelectCommits(selection.keys));
        }
    }
    if state.scroll_request.is_some() {
        ui.ctx().request_repaint();
    }
}

/// The column titles, with a handle on each edge to drag it.
fn show_header(
    ui: &mut egui::Ui,
    state: &mut LogTable,
    widths: &[f32],
    table_id: Id,
    palette: &Palette,
) {
    let (header_rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), HEADER_HEIGHT), Sense::hover());
    let painter = ui.painter().with_clip_rect(header_rect);
    let mut left = header_rect.left();
    for (index, (column, &width)) in COLUMNS.iter().zip(widths).enumerate() {
        let cell = Rect::from_x_y_ranges(left..=left + width, header_rect.y_range());
        cell_text(
            &painter,
            cell,
            column.title(),
            FontId::proportional(12.0),
            palette.text_muted,
        );
        left += width;
        if index + 1 == COLUMNS.len() {
            break;
        }

        let handle_rect = Rect::from_center_size(
            pos2(left, header_rect.center().y),
            vec2(RESIZE_HANDLE_WIDTH, HEADER_HEIGHT),
        );
        let handle = ui.interact(
            handle_rect,
            table_id.with(("resize_column", index)),
            Sense::drag(),
        );
        let active = handle.hovered() || handle.dragged();
        if active {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        let line_color = if active {
            palette.primary
        } else {
            palette.separator
        };
        painter.vline(
            left,
            header_rect.y_range().shrink(6.0),
            Stroke::new(1.0, line_color),
        );
        if handle.drag_started() {
            state.column_resize = Some(ColumnResize {
                column: index,
                start_widths: widths.to_vec(),
                dx: 0.0,
            });
        }
        if handle.dragged()
            && let Some(resize) = &mut state.column_resize
        {
            resize.dx += handle.drag_delta().x;
        }
        if handle.drag_stopped() && state.column_resize.take().is_some() {
            state.column_shares = columns::shares_of(widths);
        }
    }
    painter.hline(
        header_rect.x_range(),
        header_rect.bottom() - 0.5,
        Stroke::new(1.0, palette.separator),
    );
}

#[allow(clippy::too_many_arguments)]
fn show_row_cells(
    painter: &Painter,
    repo: &Repo,
    row: usize,
    rect: Rect,
    cell: &dyn Fn(Rect, Column) -> Rect,
    time_zone: &TimeZone,
    palette: &Palette,
    fade: &dyn Fn(Color32) -> Color32,
) {
    let body = FontId::proportional(theme::BODY_SIZE);
    let Some(commit) = row
        .checked_sub(1)
        .and_then(|index| repo.data().logs.get(index))
    else {
        let (summary, color) = if repo.data().work_dir_status.has_changes() {
            ("WIP", palette.text)
        } else {
            ("No changes in the working tree", palette.text_muted)
        };
        cell_text(
            painter,
            cell(rect, Column::Message),
            summary,
            body,
            fade(color),
        );
        return;
    };
    cell_text(
        painter,
        cell(rect, Column::Message),
        &commit.summary,
        body.clone(),
        fade(palette.text),
    );
    cell_text(
        painter,
        cell(rect, Column::Author),
        &commit.author.name,
        body,
        fade(palette.text_muted),
    );
    cell_text(
        painter,
        cell(rect, Column::Date),
        &format_date(commit.author.date_seconds, time_zone),
        FontId::proportional(13.0),
        fade(palette.text_muted),
    );
    cell_text(
        painter,
        cell(rect, Column::Sha),
        &commit.short_sha,
        FontId::monospace(12.0),
        fade(palette.text_muted),
    );
}

enum SearchStep {
    /// To the next (1) or previous (-1) match.
    Go(isize),
    Close,
}

/// The search field, its match count and arrows, over the table's top right corner.
fn show_search_bar(
    ui: &egui::Ui,
    bar: &mut SearchBar,
    table_rect: Rect,
    field_id: Id,
) -> Option<SearchStep> {
    let mut step = None;
    let palette = theme::palette(ui);
    let position = pos2(table_rect.right() - 360.0, table_rect.top() + 8.0).max(table_rect.min);
    egui::Area::new(field_id.with("area"))
        .order(Order::Foreground)
        .fixed_pos(position)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(SEARCH_ICON).color(palette.text_muted));
                    let field = ui.add(
                        egui::TextEdit::singleline(&mut bar.query)
                            .id(field_id)
                            .hint_text("Search…")
                            .desired_width(180.0),
                    );
                    if std::mem::take(&mut bar.focus_requested) {
                        field.request_focus();
                        if let Some(mut text_state) =
                            egui::text_edit::TextEditState::load(ui.ctx(), field_id)
                        {
                            let all = egui::text::CCursorRange::select_all_str(&bar.query);
                            text_state.cursor.set_char_range(Some(all));
                            text_state.store(ui.ctx(), field_id);
                        }
                    }
                    if field.lost_focus() {
                        let (enter, escape, shift) = ui.input(|input| {
                            (
                                input.key_pressed(Key::Enter),
                                input.key_pressed(Key::Escape),
                                input.modifiers.shift,
                            )
                        });
                        if escape {
                            step = Some(SearchStep::Close);
                        } else if enter {
                            step = Some(SearchStep::Go(if shift { -1 } else { 1 }));
                            field.request_focus();
                        }
                    }

                    let match_count = bar.search.matches.len();
                    let current = bar.search.current_match.map_or(0, |index| index + 1);
                    ui.label(
                        egui::RichText::new(format!("{current}/{match_count}"))
                            .color(palette.text_muted),
                    );
                    let has_matches = match_count > 0;
                    if ui
                        .add_enabled(has_matches, egui::Button::new(CHEVRON_UP))
                        .on_hover_text("Previous match (Shift+Enter)")
                        .clicked()
                    {
                        step = Some(SearchStep::Go(-1));
                    }
                    if ui
                        .add_enabled(has_matches, egui::Button::new(CHEVRON_DOWN))
                        .on_hover_text("Next match (Enter)")
                        .clicked()
                    {
                        step = Some(SearchStep::Go(1));
                    }
                    if ui.button(CLOSE).on_hover_text("Close (Esc)").clicked() {
                        step = Some(SearchStep::Close);
                    }
                });
            });
        });
    step
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scrolls_up_to_a_row_above_the_viewport() {
        assert_eq!(
            offset_to_show_row(2, 10.0 * ROW_HEIGHT, 300.0),
            Some(2.0 * ROW_HEIGHT)
        );
    }

    #[test]
    fn scrolls_down_until_a_row_below_the_viewport_is_whole() {
        let viewport_height = 5.5 * ROW_HEIGHT;
        let offset = offset_to_show_row(8, 0.0, viewport_height).unwrap();
        assert_eq!(offset + viewport_height, 9.0 * ROW_HEIGHT);
    }

    #[test]
    fn leaves_a_visible_row_where_it_is() {
        assert_eq!(offset_to_show_row(3, ROW_HEIGHT, 10.0 * ROW_HEIGHT), None);
    }

    #[test]
    fn lists_the_working_tree_row_first() {
        let mut repo = Repo::new("/repo");
        repo.update_data(|data| {
            data.logs = vec![gitgud_git::commit::Commit {
                sha: "abc".into(),
                ..Default::default()
            }];
        });
        assert_eq!(row_keys(&repo), [INDEX_ROW_SHA, "abc"]);
    }
}
