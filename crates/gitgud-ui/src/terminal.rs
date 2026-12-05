//! A PTY session's screen: draws its grid, sends keys and the size back.

use crate::theme::{self, Palette};
use egui::{Align2, Color32, CornerRadius, FontId, Pos2, Rect, Sense, Stroke, pos2, vec2};
use gitgud_core::pty::alacritty_terminal::grid::{Dimensions, Scroll};
use gitgud_core::pty::alacritty_terminal::index::{Column, Line, Point, Side};
use gitgud_core::pty::alacritty_terminal::selection::{Selection, SelectionType};
use gitgud_core::pty::alacritty_terminal::term::TermMode;
use gitgud_core::pty::alacritty_terminal::term::cell::Flags;
use gitgud_core::pty::alacritty_terminal::term::color::Colors;
use gitgud_core::pty::alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Rgb};
use gitgud_core::pty::{PtyId, PtySessions, Screen};

/// The 16 ANSI colors, as VS Code's dark terminal draws them.
const ANSI_COLORS: [u32; 16] = [
    0x000000, 0xCD3131, 0x0DBC79, 0xE5E510, 0x2472C8, 0xBC3FBC, 0x11A8CD, 0xE5E5E5, 0x666666,
    0xF14C4C, 0x23D18B, 0xF5F543, 0x3B8EEA, 0xD670D6, 0x29B8DB, 0xFFFFFF,
];
const LINE_HEIGHT: f32 = 1.2;
const PADDING: f32 = 4.0;

/// What a view keeps between frames: the size last sent to the session.
#[derive(Default)]
pub struct TerminalView {
    size: Option<(u16, u16)>,
}

/// The cell grid laid over the screen rectangle.
#[derive(Clone, Copy)]
struct CellGrid {
    origin: Pos2,
    cell_width: f32,
    cell_height: f32,
    cols: usize,
    rows: usize,
}

impl CellGrid {
    fn cell_rect(self, row: usize, col: usize, width_cells: usize) -> Rect {
        Rect::from_min_size(
            pos2(
                self.origin.x + col as f32 * self.cell_width,
                self.origin.y + row as f32 * self.cell_height,
            ),
            vec2(self.cell_width * width_cells as f32, self.cell_height),
        )
    }

    /// The visible row and column under `pos`, and which half of the cell.
    fn cell_at(self, pos: Pos2) -> (usize, usize, Side) {
        let row = ((pos.y - self.origin.y) / self.cell_height)
            .floor()
            .clamp(0.0, self.rows as f32 - 1.0) as usize;
        let x = ((pos.x - self.origin.x) / self.cell_width).max(0.0);
        let col = (x.floor() as usize).min(self.cols - 1);
        let side = if x - col as f32 > 0.5 {
            Side::Right
        } else {
            Side::Left
        };
        (row, col, side)
    }
}

fn hex_color(value: u32) -> Color32 {
    Color32::from_rgb((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

/// The color a cell's `color` stands for; the program may have redefined it (`colors`).
fn resolve_color(color: Color, colors: &Colors, palette: &Palette, is_foreground: bool) -> Color32 {
    let from_rgb = |rgb: Rgb| Color32::from_rgb(rgb.r, rgb.g, rgb.b);
    match color {
        Color::Spec(rgb) => from_rgb(rgb),
        Color::Indexed(index) => {
            colors[index as usize].map_or_else(|| indexed_color(index), from_rgb)
        }
        Color::Named(name) => {
            let index = name as usize;
            if let Some(rgb) = colors[index] {
                return from_rgb(rgb);
            }
            match name {
                NamedColor::Foreground | NamedColor::BrightForeground | NamedColor::Cursor => {
                    palette.text
                }
                NamedColor::Background => palette.background,
                NamedColor::DimForeground => palette.text_muted,
                _ if index < 16 => hex_color(ANSI_COLORS[index]),
                // DimBlack..DimWhite
                _ if (259..267).contains(&index) => {
                    hex_color(ANSI_COLORS[index - 259]).gamma_multiply(0.7)
                }
                _ if is_foreground => palette.text,
                _ => palette.background,
            }
        }
    }
}

/// The xterm 256-color palette.
fn indexed_color(index: u8) -> Color32 {
    match index {
        0..=15 => hex_color(ANSI_COLORS[index as usize]),
        16..=231 => {
            let cube = index - 16;
            let level = |value: u8| if value == 0 { 0 } else { 55 + value * 40 };
            Color32::from_rgb(level(cube / 36), level((cube / 6) % 6), level(cube % 6))
        }
        _ => Color32::from_gray(8 + (index - 232) * 10),
    }
}

/// The bytes a key press sends to the program; `app_cursor` is the program's application cursor mode.
fn key_bytes(key: egui::Key, modifiers: egui::Modifiers, app_cursor: bool) -> Option<Vec<u8>> {
    use egui::Key;
    let csi = |sequence: &str| Some(format!("\x1b[{sequence}").into_bytes());
    let cursor = |letter: char| {
        let prefix = if app_cursor { "\x1bO" } else { "\x1b[" };
        Some(format!("{prefix}{letter}").into_bytes())
    };
    if modifiers.ctrl
        && !modifiers.alt
        && let [letter] = key.name().as_bytes()
        && letter.is_ascii_alphabetic()
    {
        return Some(vec![letter.to_ascii_uppercase() - b'A' + 1]);
    }
    match key {
        Key::Enter => Some(b"\r".to_vec()),
        Key::Backspace => Some(if modifiers.ctrl {
            vec![0x08]
        } else {
            vec![0x7f]
        }),
        Key::Tab if modifiers.shift => csi("Z"),
        Key::Tab => Some(b"\t".to_vec()),
        Key::Escape => Some(b"\x1b".to_vec()),
        Key::ArrowUp => cursor('A'),
        Key::ArrowDown => cursor('B'),
        Key::ArrowRight => cursor('C'),
        Key::ArrowLeft => cursor('D'),
        Key::Home => cursor('H'),
        Key::End => cursor('F'),
        Key::Insert => csi("2~"),
        Key::Delete => csi("3~"),
        Key::PageUp => csi("5~"),
        Key::PageDown => csi("6~"),
        Key::F1 => Some(b"\x1bOP".to_vec()),
        Key::F2 => Some(b"\x1bOQ".to_vec()),
        Key::F3 => Some(b"\x1bOR".to_vec()),
        Key::F4 => Some(b"\x1bOS".to_vec()),
        _ => None,
    }
}

/// Pasted text as the program expects it: bracketed when it asked so, else with `\r` line ends.
fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    if bracketed {
        format!("\x1b[200~{text}\x1b[201~").into_bytes()
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r").into_bytes()
    }
}

/// The web address under column `col` of `line`, if any.
fn link_at(line: &str, col: usize) -> Option<String> {
    let chars: Vec<char> = line.chars().collect();
    let mut search_from = 0;
    while let Some(found) = ["https://", "http://"]
        .iter()
        .filter_map(|scheme| line[search_from..].find(scheme))
        .min()
    {
        let start_byte = search_from + found;
        let start = line[..start_byte].chars().count();
        let mut end = start;
        while end < chars.len() && !chars[end].is_whitespace() && !"\"'<>`".contains(chars[end]) {
            end += 1;
        }
        while end > start && ".,;:)]}".contains(chars[end - 1]) {
            end -= 1;
        }
        if (start..end).contains(&col) {
            return Some(chars[start..end].iter().collect());
        }
        search_from = start_byte + "http://".len();
    }
    None
}

/// Fills the available space with the session's screen.
pub fn show(
    ui: &mut egui::Ui,
    state: &mut TerminalView,
    sessions: &PtySessions,
    id: PtyId,
) -> egui::Response {
    let palette = theme::palette(ui);
    let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
    ui.painter()
        .rect_filled(rect, CornerRadius::ZERO, palette.background);
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let cell_width = ui.fonts_mut(|fonts| fonts.glyph_width(&font, 'M')).max(1.0);
    let cell_height = (font.size * LINE_HEIGHT).round().max(1.0);
    let screen_rect = rect.shrink(PADDING);
    let cols = ((screen_rect.width() / cell_width).floor() as u16).max(10);
    let rows = ((screen_rect.height() / cell_height).floor() as u16).max(2);
    if state.size != Some((cols, rows)) {
        state.size = Some((cols, rows));
        sessions.resize(id, cols, rows);
    }
    let grid = CellGrid {
        origin: screen_rect.min,
        cell_width,
        cell_height,
        cols: cols.into(),
        rows: rows.into(),
    };

    if response.clicked() || response.drag_started() || response.secondary_clicked() {
        response.request_focus();
    }
    let has_focus = response.has_focus();
    if has_focus {
        ui.memory_mut(|memory| {
            memory.set_focus_lock_filter(
                response.id,
                egui::EventFilter {
                    tab: true,
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    escape: true,
                },
            );
        });
    }

    let exit_code = sessions
        .list()
        .into_iter()
        .find(|info| info.id == id)
        .map(|info| info.exit_code);
    let Some(exit_code) = exit_code else {
        notice(
            ui,
            screen_rect,
            "This session has ended.",
            palette.text_muted,
        );
        return response;
    };

    let input = sessions.with_screen(id, |screen| {
        let input = if has_focus {
            keyboard_input(ui, screen)
        } else {
            Vec::new()
        };
        scroll(ui, &response, screen, grid, sessions, id);
        select(ui, &response, screen, grid);
        let rows_text = draw(ui, screen, grid, palette, has_focus);
        open_link(ui, &response, grid, &rows_text);
        context_menu(&response, screen, sessions, id);
        input
    });
    if let Some(input) = input.filter(|input| !input.is_empty()) {
        sessions.write(id, &input);
    }

    if let Some(code) = exit_code {
        let message = format!("Exited with code {code}.");
        let color = if code == 0 {
            palette.text_muted
        } else {
            palette.danger
        };
        notice(ui, screen_rect, &message, color);
    }
    response
}

fn notice(ui: &egui::Ui, screen_rect: Rect, message: &str, color: Color32) {
    ui.painter().text(
        screen_rect.left_bottom(),
        Align2::LEFT_BOTTOM,
        message,
        FontId::proportional(12.0),
        color,
    );
}

/// The bytes typed or pasted this frame; copies the selection on Ctrl+Shift+C (Cmd+C on macOS).
fn keyboard_input(ui: &egui::Ui, screen: &mut Screen) -> Vec<u8> {
    let mode = *screen.term.mode();
    let mut input = Vec::new();
    for event in ui.input(|input| input.events.clone()) {
        match event {
            egui::Event::Text(text) => input.extend_from_slice(text.as_bytes()),
            egui::Event::Paste(text) => {
                input.extend(paste_bytes(&text, mode.contains(TermMode::BRACKETED_PASTE)));
            }
            // Ctrl+C and Ctrl+X go to the program, as in other terminals; Cmd+C copies on macOS.
            egui::Event::Copy if cfg!(target_os = "macos") => copy_selection(ui.ctx(), screen),
            egui::Event::Copy => input.push(0x03),
            egui::Event::Cut if !cfg!(target_os = "macos") => input.push(0x18),
            egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                if modifiers.ctrl && modifiers.shift && key == egui::Key::C {
                    copy_selection(ui.ctx(), screen);
                } else if let Some(bytes) =
                    key_bytes(key, modifiers, mode.contains(TermMode::APP_CURSOR))
                {
                    input.extend(bytes);
                }
            }
            _ => {}
        }
    }
    if !input.is_empty() {
        screen.term.scroll_display(Scroll::Bottom);
    }
    input
}

fn copy_selection(ctx: &egui::Context, screen: &Screen) {
    if let Some(text) = screen.term.selection_to_string() {
        ctx.copy_text(text);
    }
}

/// The wheel scrolls the scrollback; on the alternate screen (pagers, editors) it sends arrow keys.
fn scroll(
    ui: &egui::Ui,
    response: &egui::Response,
    screen: &mut Screen,
    grid: CellGrid,
    sessions: &PtySessions,
    id: PtyId,
) {
    if !response.hovered() {
        return;
    }
    let delta_y = ui.input(|input| input.smooth_scroll_delta.y);
    let lines = (delta_y / grid.cell_height).round() as i32;
    if lines == 0 {
        return;
    }

    let mode = *screen.term.mode();
    if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
        let arrow = match (lines > 0, mode.contains(TermMode::APP_CURSOR)) {
            (true, true) => "\x1bOA",
            (true, false) => "\x1b[A",
            (false, true) => "\x1bOB",
            (false, false) => "\x1b[B",
        };
        sessions.write(id, arrow.repeat(lines.unsigned_abs() as usize).as_bytes());
    } else {
        screen.term.scroll_display(Scroll::Delta(lines));
    }
}

/// Drag selects characters, double-click a word, triple-click lines; dragging past an edge scrolls.
fn select(ui: &egui::Ui, response: &egui::Response, screen: &mut Screen, grid: CellGrid) {
    if ui.input(|input| input.modifiers.command) {
        return;
    }
    let Some(pointer) = response.interact_pointer_pos() else {
        return;
    };

    let point_at = |pos: Pos2, screen: &Screen| {
        let (row, col, side) = grid.cell_at(pos);
        let display_offset = screen.term.grid().display_offset() as i32;
        (
            Point::new(Line(row as i32 - display_offset), Column(col)),
            side,
        )
    };
    let (point, side) = point_at(pointer, screen);
    if response.triple_clicked() {
        screen.term.selection = Some(Selection::new(SelectionType::Lines, point, side));
    } else if response.double_clicked() {
        screen.term.selection = Some(Selection::new(SelectionType::Semantic, point, side));
    } else if response.drag_started_by(egui::PointerButton::Primary) {
        // From where the button went down, not where the drag threshold was crossed.
        let (start, start_side) = ui
            .input(|input| input.pointer.press_origin())
            .map_or((point, side), |origin| point_at(origin, screen));
        let mut selection = Selection::new(SelectionType::Simple, start, start_side);
        selection.update(point, side);
        screen.term.selection = Some(selection);
    } else if response.dragged_by(egui::PointerButton::Primary) {
        let screen_rect = Rect::from_min_size(
            grid.origin,
            vec2(
                grid.cols as f32 * grid.cell_width,
                grid.rows as f32 * grid.cell_height,
            ),
        );
        if pointer.y < screen_rect.top() {
            screen.term.scroll_display(Scroll::Delta(1));
        } else if pointer.y > screen_rect.bottom() {
            screen.term.scroll_display(Scroll::Delta(-1));
        }
        let (point, side) = point_at(pointer, screen);
        if let Some(selection) = screen.term.selection.as_mut() {
            selection.update(point, side);
        }
        ui.ctx().request_repaint();
    } else if response.clicked() {
        screen.term.selection = None;
    }
}

/// Draws the cells and the cursor; returns each visible row's text, for links.
fn draw(
    ui: &egui::Ui,
    screen: &Screen,
    grid: CellGrid,
    palette: &Palette,
    has_focus: bool,
) -> Vec<String> {
    let painter = ui.painter().with_clip_rect(Rect::from_min_size(
        grid.origin,
        vec2(
            grid.cols as f32 * grid.cell_width,
            grid.rows as f32 * grid.cell_height,
        ),
    ));
    let font = egui::TextStyle::Monospace.resolve(ui.style());
    let content = screen.term.renderable_content();
    let display_offset = content.display_offset as i32;
    let colors = content.colors;
    let mut rows_text: Vec<Vec<char>> = vec![Vec::new(); grid.rows];

    for cell in content.display_iter {
        let line = cell.point.line.0 + display_offset;
        if line < 0 || line as usize >= grid.rows || cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
            continue;
        }
        let (row, col) = (line as usize, cell.point.column.0);
        let mut foreground = resolve_color(cell.fg, colors, palette, true);
        let mut background = resolve_color(cell.bg, colors, palette, false);
        if cell.flags.contains(Flags::INVERSE) {
            std::mem::swap(&mut foreground, &mut background);
        }
        if cell.flags.contains(Flags::DIM) {
            foreground = foreground.gamma_multiply(0.7);
        }
        if content
            .selection
            .is_some_and(|selection| selection.contains(cell.point))
        {
            background = palette.row_selected;
        }
        let is_wide = cell.flags.contains(Flags::WIDE_CHAR);
        let cell_rect = grid.cell_rect(row, col, if is_wide { 2 } else { 1 });
        if background != palette.background {
            painter.rect_filled(cell_rect, CornerRadius::ZERO, background);
        }

        let character = if cell.c == '\0' { ' ' } else { cell.c };
        let row_text = &mut rows_text[row];
        row_text.resize(row_text.len().max(col), ' ');
        row_text.push(character);
        if character == ' ' || cell.flags.contains(Flags::HIDDEN) {
            continue;
        }
        // Each glyph at its own cell, so wide characters and combining marks never shift the row.
        let mut text = character.to_string();
        if let Some(marks) = cell.zerowidth() {
            text.extend(marks);
        }
        let mut format = egui::TextFormat {
            font_id: font.clone(),
            color: foreground,
            italics: cell.flags.contains(Flags::ITALIC),
            ..Default::default()
        };
        if cell.flags.intersects(Flags::ALL_UNDERLINES) {
            format.underline = Stroke::new(1.0, foreground);
        }
        if cell.flags.contains(Flags::STRIKEOUT) {
            format.strikethrough = Stroke::new(1.0, foreground);
        }
        let galley = ui.fonts_mut(|fonts| {
            fonts.layout_job(egui::text::LayoutJob::single_section(text, format))
        });
        let top = cell_rect.top() + (grid.cell_height - galley.size().y) / 2.0;
        painter.galley(pos2(cell_rect.left(), top), galley, foreground);
        if cell.flags.contains(Flags::BOLD) {
            // Overdrawn one pixel right: the monospace font has no bold face.
            let galley = ui.fonts_mut(|fonts| {
                fonts.layout_job(egui::text::LayoutJob::single_section(
                    character.to_string(),
                    egui::TextFormat::simple(font.clone(), foreground),
                ))
            });
            painter.galley(pos2(cell_rect.left() + 1.0, top), galley, foreground);
        }
    }

    let cursor = content.cursor;
    let cursor_line = cursor.point.line.0 + display_offset;
    if cursor.shape != CursorShape::Hidden && cursor_line >= 0 && (cursor_line as usize) < grid.rows
    {
        let cursor_rect = grid.cell_rect(cursor_line as usize, cursor.point.column.0, 1);
        let color = palette.text;
        if has_focus && cursor.shape == CursorShape::Block {
            painter.rect_filled(cursor_rect, CornerRadius::ZERO, color.gamma_multiply(0.6));
        } else if cursor.shape == CursorShape::Underline {
            let underline = Rect::from_min_max(
                pos2(cursor_rect.left(), cursor_rect.bottom() - 2.0),
                cursor_rect.right_bottom(),
            );
            painter.rect_filled(underline, CornerRadius::ZERO, color);
        } else if cursor.shape == CursorShape::Beam {
            let beam = Rect::from_min_size(cursor_rect.min, vec2(2.0, cursor_rect.height()));
            painter.rect_filled(beam, CornerRadius::ZERO, color);
        } else {
            painter.rect_stroke(
                cursor_rect,
                CornerRadius::ZERO,
                Stroke::new(1.0, color),
                egui::StrokeKind::Inside,
            );
        }
    }

    rows_text
        .into_iter()
        .map(|row| row.into_iter().collect())
        .collect()
}

/// Ctrl+click (Cmd+click) opens the link under the pointer.
fn open_link(ui: &egui::Ui, response: &egui::Response, grid: CellGrid, rows_text: &[String]) {
    if !response.clicked() || !ui.input(|input| input.modifiers.command) {
        return;
    }
    let Some(pointer) = response.interact_pointer_pos() else {
        return;
    };
    let (row, col, _) = grid.cell_at(pointer);
    if let Some(url) = rows_text.get(row).and_then(|line| link_at(line, col)) {
        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
    }
}

fn context_menu(response: &egui::Response, screen: &mut Screen, sessions: &PtySessions, id: PtyId) {
    response.context_menu(|ui| {
        if ui
            .add_enabled(screen.term.selection.is_some(), egui::Button::new("Copy"))
            .clicked()
        {
            copy_selection(ui.ctx(), screen);
            ui.close();
        }
        if ui.button("Paste").clicked() {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
            ui.close();
        }
        if ui.button("Select all").clicked() {
            let grid = screen.term.grid();
            let first = Point::new(Line(-(grid.history_size() as i32)), Column(0));
            let last = Point::new(Line(grid.screen_lines() as i32 - 1), grid.last_column());
            let mut selection = Selection::new(SelectionType::Simple, first, Side::Left);
            selection.update(last, Side::Right);
            screen.term.selection = Some(selection);
            ui.close();
        }
        if ui.button("Clear scrollback").clicked() {
            screen.term.grid_mut().clear_history();
            ui.close();
        }
        if ui.button("Kill").clicked() {
            sessions.kill(id);
            ui.close();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Key, Modifiers};

    #[test]
    fn encodes_keys_for_the_program() {
        assert_eq!(
            key_bytes(Key::Tab, Modifiers::NONE, false),
            Some(b"\t".to_vec())
        );
        assert_eq!(
            key_bytes(Key::Tab, Modifiers::SHIFT, false),
            Some(b"\x1b[Z".to_vec())
        );
        assert_eq!(
            key_bytes(Key::ArrowUp, Modifiers::NONE, false),
            Some(b"\x1b[A".to_vec())
        );
        assert_eq!(
            key_bytes(Key::ArrowUp, Modifiers::NONE, true),
            Some(b"\x1bOA".to_vec())
        );
        assert_eq!(key_bytes(Key::C, Modifiers::CTRL, false), Some(vec![3]));
        assert_eq!(key_bytes(Key::D, Modifiers::CTRL, false), Some(vec![4]));
        assert_eq!(key_bytes(Key::A, Modifiers::NONE, false), None);
    }

    #[test]
    fn pastes_bracketed_or_with_carriage_returns() {
        assert_eq!(paste_bytes("a\nb", true), b"\x1b[200~a\nb\x1b[201~");
        assert_eq!(paste_bytes("a\r\nb\nc", false), b"a\rb\rc");
    }

    #[test]
    fn finds_the_link_under_the_pointer() {
        let line = "see https://example.invalid/a, or http://b.invalid";
        assert_eq!(
            link_at(line, 6).as_deref(),
            Some("https://example.invalid/a")
        );
        assert_eq!(link_at(line, 30), None);
        assert_eq!(link_at(line, 40).as_deref(), Some("http://b.invalid"));
        assert_eq!(link_at(line, 1), None);
    }

    #[test]
    fn maps_the_256_color_palette() {
        assert_eq!(indexed_color(1), hex_color(ANSI_COLORS[1]));
        assert_eq!(indexed_color(16), Color32::from_rgb(0, 0, 0));
        assert_eq!(indexed_color(231), Color32::from_rgb(255, 255, 255));
        assert_eq!(indexed_color(232), Color32::from_gray(8));
    }
}
