//! The text diff: line numbers, added and removed lines, changed words, line selection.

use std::collections::HashSet;

use egui::{
    Align, Align2, Color32, FontId, Layout, PointerButton, Pos2, Rangef, Rect, Sense, UiBuilder,
    Vec2, vec2,
};
use gitgud_core::repos::DiffView;
use gitgud_git::diff::TextDiff;

use super::hunk_actions::{self, DiffEditorSide};
use super::lines::{DisplayLine, DisplayText, Row, rows, selected_lines};
use crate::app::ViewContext;
use crate::commit_section::SelectedFile;
use crate::theme::{self, Palette};

const TEXT_PADDING: f32 = 6.0;
/// Width of the column holding each change's buttons.
const BUTTONS_WIDTH: f32 = 52.0;

/// Rows selected by a click or a drag, on one side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RowSelection {
    side: DiffEditorSide,
    anchor_row: usize,
    cursor_row: usize,
}

impl RowSelection {
    fn rows(&self) -> std::ops::RangeInclusive<usize> {
        self.anchor_row.min(self.cursor_row)..=self.anchor_row.max(self.cursor_row)
    }
}

/// The text diff's state kept between frames.
#[derive(Default)]
pub struct TextView {
    rows: Vec<Row>,
    /// The diff generation and view `rows` were built for.
    rows_built_for: Option<(u64, DiffView)>,
    /// Folds of the hunk view the user opened, keyed by their first original line.
    expanded_folds: HashSet<usize>,
    selection: Option<RowSelection>,
    horizontal_offset: f32,
    /// Scrolls to the first change on the next frame.
    reveal_first_change: bool,
}

impl TextView {
    /// A new diff was loaded: another file's starts scrolled to its first change, unselected.
    pub fn on_new_diff(&mut self, same_file: bool) {
        self.rows_built_for = None;
        if !same_file {
            self.expanded_folds.clear();
            self.selection = None;
            self.horizontal_offset = 0.0;
            self.reveal_first_change = true;
        }
    }
}

/// Sizes of the monospace grid.
struct Metrics {
    font: FontId,
    char_width: f32,
    number_width: f32,
}

/// The x ranges of a row's columns. The inline views draw both sides' text in the same column.
struct Columns {
    original_number: Rangef,
    modified_number: Rangef,
    buttons: Rangef,
    original_text: Rangef,
    modified_text: Rangef,
}

impl Columns {
    fn new(x_range: Rangef, metrics: &Metrics, split: bool) -> Self {
        let left = x_range.min;
        let number = metrics.number_width;
        if split {
            let pane = ((x_range.span() - BUTTONS_WIDTH) / 2.0).max(number);
            let buttons = Rangef::new(left + pane, left + pane + BUTTONS_WIDTH);
            Self {
                original_number: Rangef::new(left, left + number),
                original_text: Rangef::new(left + number, buttons.min),
                buttons,
                modified_number: Rangef::new(buttons.max, buttons.max + number),
                modified_text: Rangef::new(
                    buttons.max + number,
                    x_range.max.max(buttons.max + number),
                ),
            }
        } else {
            let buttons = Rangef::new(left + 2.0 * number, left + 2.0 * number + BUTTONS_WIDTH);
            let text = Rangef::new(buttons.max, x_range.max.max(buttons.max));
            Self {
                original_number: Rangef::new(left, left + number),
                modified_number: Rangef::new(left + number, buttons.min),
                buttons,
                original_text: text,
                modified_text: text,
            }
        }
    }

    fn text(&self, side: DiffEditorSide) -> Rangef {
        match side {
            DiffEditorSide::Original => self.original_text,
            DiffEditorSide::Modified => self.modified_text,
        }
    }

    fn number(&self, side: DiffEditorSide) -> Rangef {
        match side {
            DiffEditorSide::Original => self.original_number,
            DiffEditorSide::Modified => self.modified_number,
        }
    }
}

/// A loaded text diff.
pub struct ShownText<'a> {
    pub diff: &'a TextDiff,
    pub text: &'a DisplayText,
    /// Changes with each diff loaded.
    pub generation: u64,
}

pub fn show(
    ui: &mut egui::Ui,
    state: &mut TextView,
    view: &mut ViewContext,
    file: &SelectedFile,
    shown: ShownText,
    diff_view: DiffView,
) {
    let ShownText {
        diff,
        text,
        generation,
    } = shown;
    if state.rows_built_for != Some((generation, diff_view)) {
        state.rows = rows(diff, diff_view, &state.expanded_folds);
        state.rows_built_for = Some((generation, diff_view));
        if state
            .selection
            .is_some_and(|selection| *selection.rows().end() >= state.rows.len())
        {
            state.selection = None;
        }
    }

    let font = FontId::monospace(ui.style().text_styles[&egui::TextStyle::Monospace].size);
    let (row_height, char_width) = ui.fonts_mut(|fonts| {
        (
            (fonts.row_height(&font) + 4.0).round(),
            fonts.glyph_width(&font, '0'),
        )
    });
    let digits = text
        .original
        .len()
        .max(text.modified.len())
        .max(1)
        .to_string()
        .len();
    let metrics = Metrics {
        number_width: digits as f32 * char_width + 2.0 * TEXT_PADDING,
        font,
        char_width,
    };
    let split = diff_view == DiffView::Split;
    let palette = theme::palette(ui);

    let mut scroll_area = egui::ScrollArea::vertical()
        .id_salt("text_diff")
        .auto_shrink([false, false]);
    if state.reveal_first_change && !state.rows.is_empty() {
        state.reveal_first_change = false;
        if let Some(first_change_row) = state.rows.iter().position(|row| row.change().is_some()) {
            let centered = first_change_row as f32 * row_height - ui.available_height() / 2.0;
            scroll_area = scroll_area.vertical_scroll_offset(centered.max(0.0));
        }
    }

    scroll_area.show_viewport(ui, |ui, viewport| {
        let content_rect = Rect::from_min_size(
            ui.max_rect().min,
            vec2(ui.available_width(), state.rows.len() as f32 * row_height),
        );
        ui.set_min_size(content_rect.size());
        let columns = Columns::new(content_rect.x_range(), &metrics, split);
        let visible_rows = (viewport.min.y / row_height).floor().max(0.0) as usize
            ..((viewport.max.y / row_height).ceil() as usize + 1).min(state.rows.len());
        let row_rect = |row: usize| {
            Rect::from_x_y_ranges(
                content_rect.x_range(),
                Rangef::new(
                    content_rect.top() + row as f32 * row_height,
                    content_rect.top() + (row + 1) as f32 * row_height,
                ),
            )
        };

        let response = ui.interact(
            content_rect,
            ui.make_persistent_id("text_diff_rows"),
            Sense::click_and_drag(),
        );
        let text_width = if split {
            columns.original_text.span()
        } else {
            columns.modified_text.span()
        };
        let max_offset =
            (text.max_columns as f32 * char_width + 2.0 * TEXT_PADDING - text_width).max(0.0);
        if response.hovered() {
            let horizontal_delta = ui.input(|input| input.smooth_scroll_delta.x);
            state.horizontal_offset -= horizontal_delta;
        }
        state.horizontal_offset = state.horizontal_offset.clamp(0.0, max_offset);

        let row_count = state.rows.len();
        let row_at = move |pos: Pos2| {
            let row = ((pos.y - content_rect.top()) / row_height).floor().max(0.0) as usize;
            row.min(row_count.saturating_sub(1))
        };
        let side_at = |pos: Pos2, row: &Row| {
            if split {
                if pos.x < columns.buttons.min {
                    DiffEditorSide::Original
                } else {
                    DiffEditorSide::Modified
                }
            } else if row.line(DiffEditorSide::Modified).is_some() {
                DiffEditorSide::Modified
            } else {
                DiffEditorSide::Original
            }
        };
        select(ui, state, &response, row_at, side_at, row_height);

        let lines = state
            .selection
            .and_then(|selection| selected_lines(&state.rows, selection.side, selection.rows()));
        if let Some(lines) = lines {
            response.context_menu(|ui| hunk_actions::context_menu(ui, view, file, diff, lines));
        }

        let painter = ui.painter().clone();
        if split {
            let separator = Rect::from_x_y_ranges(
                columns.buttons,
                viewport.translate(content_rect.min.to_vec2()).y_range(),
            );
            painter.rect_filled(separator, 0.0, palette.chrome);
        }
        let mut changes_with_buttons = HashSet::new();
        for row_index in visible_rows {
            let rect = row_rect(row_index);
            let row = state.rows[row_index];
            let selected_side = state
                .selection
                .filter(|selection| selection.rows().contains(&row_index))
                .map(|selection| selection.side);
            match row {
                Row::Lines {
                    original,
                    modified,
                    change,
                } => {
                    let changed = change.is_some();
                    let paint = RowPainter {
                        painter: &painter,
                        palette,
                        metrics: &metrics,
                        rect,
                        horizontal_offset: state.horizontal_offset,
                    };
                    if split {
                        for (side, line, lines) in [
                            (DiffEditorSide::Original, original, &text.original),
                            (DiffEditorSide::Modified, modified, &text.modified),
                        ] {
                            let cell =
                                Rangef::new(columns.number(side).min, columns.text(side).max);
                            paint.background(cell, line_fill(palette, side, line, changed));
                            if selected_side == Some(side) && line.is_some() {
                                paint.background(cell, palette.row_selected);
                            }
                            if let Some(line) = line {
                                paint.number(columns.number(side), line);
                                paint.text(
                                    columns.text(side),
                                    &lines[line],
                                    word_fill(palette, side, changed),
                                );
                            }
                        }
                    } else {
                        let (side, line, lines) = match modified {
                            Some(line) => (DiffEditorSide::Modified, line, &text.modified),
                            None => (
                                DiffEditorSide::Original,
                                original.unwrap_or(0),
                                &text.original,
                            ),
                        };
                        paint.background(
                            rect.x_range(),
                            line_fill(palette, side, Some(line), changed),
                        );
                        if selected_side.is_some_and(|selected| row.line(selected).is_some()) {
                            paint.background(rect.x_range(), palette.row_selected);
                        }
                        if let Some(line) = original {
                            paint.number(columns.original_number, line);
                        }
                        if let Some(line) = modified {
                            paint.number(columns.modified_number, line);
                        }
                        if let Some(line) = lines.get(line) {
                            paint.text(
                                columns.modified_text,
                                line,
                                word_fill(palette, side, changed),
                            );
                        }
                    }
                    if let Some(change) = change
                        && diff_view != DiffView::Hunk
                        && changes_with_buttons.insert(change)
                    {
                        let buttons_rect = Rect::from_x_y_ranges(columns.buttons, rect.y_range());
                        change_buttons(ui, view, file, diff, change, buttons_rect);
                    }
                }
                Row::Folded { count, .. } => {
                    painter.rect_filled(rect, 0.0, palette.chrome);
                    painter.text(
                        Pos2::new(columns.modified_text.min + TEXT_PADDING, rect.center().y),
                        Align2::LEFT_CENTER,
                        format!("⋯ {count} unchanged lines"),
                        FontId::proportional(12.0),
                        palette.text_muted,
                    );
                    if response.hovered()
                        && ui
                            .input(|input| input.pointer.hover_pos())
                            .is_some_and(|pos| rect.contains(pos))
                    {
                        ui.set_cursor_icon(egui::CursorIcon::PointingHand);
                    }
                }
                Row::ChangeHeader(change) => {
                    painter.rect_filled(rect, 0.0, palette.chrome);
                    let buttons_rect = Rect::from_x_y_ranges(
                        Rangef::new(rect.left() + TEXT_PADDING, rect.right()),
                        rect.y_range(),
                    );
                    change_buttons(ui, view, file, diff, change, buttons_rect);
                }
            }
        }
    });
}

/// Starts, extends and moves the selection; a click on a fold opens it.
fn select(
    ui: &egui::Ui,
    state: &mut TextView,
    response: &egui::Response,
    row_at: impl Fn(Pos2) -> usize,
    side_at: impl Fn(Pos2, &Row) -> DiffEditorSide,
    row_height: f32,
) {
    if state.rows.is_empty() {
        return;
    }
    let (pointer_pos, press_origin, primary_pressed, secondary_pressed, shift) =
        ui.input(|input| {
            (
                input.pointer.interact_pos(),
                input.pointer.press_origin(),
                input.pointer.primary_pressed(),
                input.pointer.secondary_pressed(),
                input.modifiers.shift,
            )
        });

    if response.clicked()
        && let Some(pos) = pointer_pos
        && let Row::Folded { original, .. } = state.rows[row_at(pos)]
    {
        state.expanded_folds.insert(original);
        state.rows_built_for = None;
        state.selection = None;
        return;
    }

    if primary_pressed
        && response.hovered()
        && let Some(pos) = press_origin.or(pointer_pos)
    {
        let row = row_at(pos);
        match state.selection.as_mut() {
            Some(selection) if shift => selection.cursor_row = row,
            _ => {
                state.selection = Some(RowSelection {
                    side: side_at(pos, &state.rows[row]),
                    anchor_row: row,
                    cursor_row: row,
                });
            }
        }
    }

    if response.dragged_by(PointerButton::Primary)
        && let Some(pos) = pointer_pos
        && let Some(selection) = state.selection.as_mut()
    {
        selection.cursor_row = row_at(pos);
        let clip = ui.clip_rect();
        if pos.y < clip.top() {
            ui.scroll_with_delta(Vec2::new(0.0, row_height));
        } else if pos.y > clip.bottom() {
            ui.scroll_with_delta(Vec2::new(0.0, -row_height));
        }
    }

    // A right click outside the selection selects its own row first.
    if secondary_pressed
        && response.hovered()
        && let Some(pos) = pointer_pos
    {
        let row = row_at(pos);
        let side = side_at(pos, &state.rows[row]);
        let inside = state
            .selection
            .is_some_and(|selection| selection.side == side && selection.rows().contains(&row));
        if !inside {
            state.selection = Some(RowSelection {
                side,
                anchor_row: row,
                cursor_row: row,
            });
        }
    }
}

fn change_buttons(
    ui: &mut egui::Ui,
    view: &mut ViewContext,
    file: &SelectedFile,
    diff: &TextDiff,
    change: usize,
    rect: Rect,
) {
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(rect)
            .id_salt(("change_buttons", change))
            .layout(Layout::left_to_right(Align::Center)),
        |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            hunk_actions::change_buttons(ui, view, file, diff, change);
        },
    );
}

fn line_fill(
    palette: &Palette,
    side: DiffEditorSide,
    line: Option<usize>,
    changed: bool,
) -> Color32 {
    match (changed, line, side) {
        (false, _, _) => Color32::TRANSPARENT,
        (true, None, _) => palette.separator,
        (true, Some(_), DiffEditorSide::Original) => palette.diff_removed_line,
        (true, Some(_), DiffEditorSide::Modified) => palette.diff_added_line,
    }
}

fn word_fill(palette: &Palette, side: DiffEditorSide, changed: bool) -> Option<Color32> {
    match (changed, side) {
        (false, _) => None,
        (true, DiffEditorSide::Original) => Some(palette.diff_removed_word),
        (true, DiffEditorSide::Modified) => Some(palette.diff_added_word),
    }
}

/// Paints one row's cells.
struct RowPainter<'a> {
    painter: &'a egui::Painter,
    palette: &'a Palette,
    metrics: &'a Metrics,
    rect: Rect,
    horizontal_offset: f32,
}

impl RowPainter<'_> {
    fn background(&self, x_range: Rangef, fill: Color32) {
        if fill != Color32::TRANSPARENT {
            self.painter.rect_filled(
                Rect::from_x_y_ranges(x_range, self.rect.y_range()),
                0.0,
                fill,
            );
        }
    }

    fn number(&self, x_range: Rangef, line: usize) {
        self.painter.text(
            Pos2::new(x_range.max - TEXT_PADDING, self.rect.center().y),
            Align2::RIGHT_CENTER,
            (line + 1).to_string(),
            self.metrics.font.clone(),
            self.palette.text_muted,
        );
    }

    /// The columns of `line` within view, its changed words filled with `word_fill`.
    fn text(&self, x_range: Rangef, line: &DisplayLine, word_fill: Option<Color32>) {
        let char_width = self.metrics.char_width;
        let clip = Rect::from_x_y_ranges(x_range, self.rect.y_range());
        let painter = self
            .painter
            .with_clip_rect(clip.intersect(self.painter.clip_rect()));
        let origin = x_range.min + TEXT_PADDING - self.horizontal_offset;
        let column_x = |column: usize| origin + column as f32 * char_width;

        if let Some(word_fill) = word_fill {
            for columns in &line.word_highlights {
                let highlight = Rect::from_x_y_ranges(
                    Rangef::new(column_x(columns.start), column_x(columns.end)),
                    self.rect.y_range(),
                );
                painter.rect_filled(highlight, 0.0, word_fill);
            }
        }

        let first_column = (self.horizontal_offset / char_width).floor().max(0.0) as usize;
        let column_count = (x_range.span() / char_width).ceil() as usize + 2;
        let visible: String = line
            .text
            .chars()
            .skip(first_column)
            .take(column_count)
            .collect();
        painter.text(
            Pos2::new(column_x(first_column), self.rect.center().y),
            Align2::LEFT_CENTER,
            visible,
            self.metrics.font.clone(),
            self.palette.text,
        );
    }
}
