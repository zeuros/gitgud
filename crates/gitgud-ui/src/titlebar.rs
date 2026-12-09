//! The undecorated window's chrome: the title bar holding the tabs, and the resize edges.
//! Cut down from GitCraft's `crates/gitcraft/src/app/frame.rs`.

mod bonfire;

use crate::{fonts, theme};
use egui::{
    Align2, Area, Color32, CursorIcon, FontFamily, FontId, Id, LayerId, Order, Rect,
    ResizeDirection, Sense, Stroke, StrokeKind, Ui, ViewportCommand, pos2, vec2,
};

pub const HEIGHT: f32 = 40.0;
/// The tabs' center, from the bar's top.
pub const TABS_CENTER_Y: f32 = HEIGHT / 2.0 + crate::tabs::TAB_TOP / 2.0;
const BUTTON_SIZE: f32 = 28.0;
const BUTTON_PADDING: f32 = 8.0;
/// How far in from the window's border the resize edges reach; corners twice as far.
const EDGE_WIDTH: f32 = 5.0;
const GAP: f32 = 8.0;

/// The title bar's state kept between frames.
#[derive(Default)]
pub struct Titlebar {
    bonfire: bonfire::Bonfire,
}

/// The close button's click area in the title `bar`, at its right as in 2.x.
pub fn close_button_rect(bar: Rect) -> Rect {
    Rect::from_center_size(
        pos2(
            bar.right() - BUTTON_PADDING - BUTTON_SIZE / 2.0,
            bar.center().y,
        ),
        vec2(BUTTON_SIZE, BUTTON_SIZE),
    )
}

/// The resize handles of a `window` rect, edges first and corners last so corners win.
pub fn resize_zones(window: Rect) -> [(Rect, ResizeDirection); 8] {
    let (width, height) = (window.width(), window.height());
    let corner = EDGE_WIDTH * 2.0;
    let at = |x: f32, y: f32, zone_width: f32, zone_height: f32| {
        Rect::from_min_size(window.min + vec2(x, y), vec2(zone_width, zone_height))
    };
    use ResizeDirection as Direction;
    [
        (
            at(corner, 0.0, width - 2.0 * corner, EDGE_WIDTH),
            Direction::North,
        ),
        (
            at(
                corner,
                height - EDGE_WIDTH,
                width - 2.0 * corner,
                EDGE_WIDTH,
            ),
            Direction::South,
        ),
        (
            at(0.0, corner, EDGE_WIDTH, height - 2.0 * corner),
            Direction::West,
        ),
        (
            at(
                width - EDGE_WIDTH,
                corner,
                EDGE_WIDTH,
                height - 2.0 * corner,
            ),
            Direction::East,
        ),
        (at(0.0, 0.0, corner, corner), Direction::NorthWest),
        (
            at(width - corner, 0.0, corner, corner),
            Direction::NorthEast,
        ),
        (
            at(0.0, height - corner, corner, corner),
            Direction::SouthWest,
        ),
        (
            at(width - corner, height - corner, corner, corner),
            Direction::SouthEast,
        ),
    ]
}

fn resize_cursor(direction: ResizeDirection) -> CursorIcon {
    match direction {
        ResizeDirection::North => CursorIcon::ResizeNorth,
        ResizeDirection::South => CursorIcon::ResizeSouth,
        ResizeDirection::West => CursorIcon::ResizeWest,
        ResizeDirection::East => CursorIcon::ResizeEast,
        ResizeDirection::NorthWest => CursorIcon::ResizeNorthWest,
        ResizeDirection::NorthEast => CursorIcon::ResizeNorthEast,
        ResizeDirection::SouthWest => CursorIcon::ResizeSouthWest,
        ResizeDirection::SouthEast => CursorIcon::ResizeSouthEast,
    }
}

fn maximized(ctx: &egui::Context) -> bool {
    ctx.input(|input| input.viewport().maximized.unwrap_or(false))
}

fn fullscreen(ctx: &egui::Context) -> bool {
    ctx.input(|input| input.viewport().fullscreen.unwrap_or(false))
}

/// The window's top row, like a browser's: the fire and the app's name, `content` (the tabs) in the rect it's
/// given, and the close button. Dragging its empty space moves the window, a double click maximizes it.
pub fn show(
    ui: &mut Ui,
    state: &mut Titlebar,
    is_refreshing: bool,
    content: impl FnOnce(&mut Ui, Rect),
) {
    let palette = theme::palette(ui);
    let is_maximized = maximized(ui.ctx());
    egui::Panel::top("titlebar")
        .exact_size(HEIGHT)
        .frame(egui::Frame::new().fill(palette.chrome))
        .show_separator_line(false)
        .show(ui, |ui| {
            let bar = ui.max_rect();
            ui.painter().line_segment(
                [bar.left_bottom(), bar.right_bottom()],
                Stroke::new(1.0, palette.separator),
            );

            // Before the rest, so the tabs and buttons sit on top and take their own clicks.
            let empty_area =
                ui.interact(bar, Id::NULL.with("titlebar_drag"), Sense::click_and_drag());
            if empty_area.double_clicked() {
                ui.ctx()
                    .send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
            } else if empty_area.drag_started_by(egui::PointerButton::Primary) {
                ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
            }

            // On the tabs' center line.
            let center_y = bar.top() + TABS_CENTER_Y;
            let bonfire = state
                .bonfire
                .show(ui, bar.left() + GAP, center_y, is_refreshing);
            let name_color = if ui.visuals().dark_mode {
                Color32::from_rgb(0xf3, 0xc8, 0x6b)
            } else {
                Color32::from_rgb(0xa0, 0x58, 0x00)
            };
            let name = ui.painter().text(
                pos2(bonfire.right() + GAP, center_y),
                Align2::LEFT_CENTER,
                "GitGud",
                FontId::new(15.0, FontFamily::Name(fonts::BOLD.into())),
                name_color,
            );

            let close = close_button_rect(bar);
            close_button(ui, close);
            let content_rect = Rect::from_x_y_ranges(
                (name.right() + 2.0 * GAP)..=(close.left() - GAP),
                bar.y_range(),
            );
            content(ui, content_rect);
        });
}

/// A round button as 2.x draws it: a faint disc of the text color, stronger on hover and press.
fn close_button(ui: &mut Ui, rect: Rect) {
    let palette = theme::palette(ui);
    let response = ui.interact(rect, Id::NULL.with("close_window"), Sense::click());
    let fill_alpha = if response.is_pointer_button_down_on() {
        0.28
    } else if response.hovered() {
        0.18
    } else {
        0.08
    };
    let painter = ui.painter();
    painter.circle_filled(
        rect.center(),
        BUTTON_SIZE / 2.0,
        palette.text.gamma_multiply(fill_alpha),
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        fonts::CLOSE,
        FontId::proportional(11.0),
        palette.text,
    );
    if response.on_hover_text("Close").clicked() {
        ui.ctx().send_viewport_cmd(ViewportCommand::Close);
    }
}

/// Invisible resize handles along the window's edges, and a thin outline, unless maximized.
pub fn resize_edges(ctx: &egui::Context) {
    if maximized(ctx) || fullscreen(ctx) {
        return;
    }
    let window = ctx.content_rect();
    let bar = Rect::from_min_size(window.min, vec2(window.width(), HEIGHT));
    let close = close_button_rect(bar);
    let hovered_button = ctx
        .pointer_hover_pos()
        .is_some_and(|pointer| close.contains(pointer))
        .then_some(close);

    // Above dialogs and menus, which would otherwise cover the edges once raised.
    let id = Id::NULL.with("resize_edges");
    ctx.move_to_top(LayerId::new(Order::Tooltip, id));
    Area::new(id)
        .order(Order::Tooltip)
        .fixed_pos(window.min)
        .show(ctx, |ui| {
            for (index, (rect, direction)) in resize_zones(window).into_iter().enumerate() {
                // A window button under the pointer takes the click.
                if hovered_button.is_some_and(|button| button.intersects(rect)) {
                    continue;
                }
                let response =
                    ui.interact(rect, Id::NULL.with(("resize_edge", index)), Sense::drag());
                if response.hovered() {
                    ctx.set_cursor_icon(resize_cursor(direction));
                }
                if response.drag_started() {
                    ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
                }
            }
            ui.painter().rect_stroke(
                window.shrink(0.5),
                0.0,
                Stroke::new(1.0, theme::palette(ui).border),
                StrokeKind::Inside,
            );
        });
}

#[cfg(test)]
mod tests;
