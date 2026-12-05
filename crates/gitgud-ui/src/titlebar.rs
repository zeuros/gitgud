//! The undecorated window's chrome: the title bar with its buttons, and the resize edges.
//! Cut down from GitCraft's `crates/gitcraft/src/app/frame.rs`.

use crate::{fonts, theme};
use egui::{
    Align2, Area, CursorIcon, FontFamily, FontId, Id, LayerId, Order, Rect, ResizeDirection, Sense,
    Stroke, StrokeKind, Ui, ViewportCommand, pos2, vec2,
};

pub const HEIGHT: f32 = 40.0;
const BUTTON_SIZE: f32 = 28.0;
const BUTTON_GAP: f32 = 4.0;
const BUTTON_PADDING: f32 = 8.0;
/// How far in from the window's border the resize edges reach; corners twice as far.
const EDGE_WIDTH: f32 = 5.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowButton {
    Minimize,
    Maximize,
    Close,
}

/// The buttons' click areas in the title `bar`, right-aligned as 2.x does.
pub fn button_rects(bar: Rect) -> [(WindowButton, Rect); 3] {
    let center_y = bar.center().y;
    let rect_at = |index_from_right: f32| {
        let right = bar.right() - BUTTON_PADDING - index_from_right * (BUTTON_SIZE + BUTTON_GAP);
        Rect::from_center_size(
            pos2(right - BUTTON_SIZE / 2.0, center_y),
            vec2(BUTTON_SIZE, BUTTON_SIZE),
        )
    };
    [
        (WindowButton::Minimize, rect_at(2.0)),
        (WindowButton::Maximize, rect_at(1.0)),
        (WindowButton::Close, rect_at(0.0)),
    ]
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

/// The title bar along the window's top: dragging it moves the window, a double click maximizes it.
pub fn show(ui: &mut Ui, title: &str) {
    if fullscreen(ui.ctx()) {
        return;
    }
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

            // Before the buttons, so they sit on top and take their own clicks.
            let empty_area =
                ui.interact(bar, Id::NULL.with("titlebar_drag"), Sense::click_and_drag());
            if empty_area.double_clicked() {
                ui.ctx()
                    .send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
            } else if empty_area.drag_started_by(egui::PointerButton::Primary) {
                ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
            }

            ui.painter().text(
                pos2(bar.left() + 12.0, bar.center().y),
                Align2::LEFT_CENTER,
                title,
                FontId::new(theme::BODY_SIZE, FontFamily::Name(fonts::BOLD.into())),
                palette.text,
            );
            for (button, rect) in button_rects(bar) {
                window_button(ui, button, rect, is_maximized);
            }
        });
}

/// A round button as 2.x draws them: a faint disc of the text color, stronger on hover and press.
fn window_button(ui: &mut Ui, button: WindowButton, rect: Rect, is_maximized: bool) {
    let palette = theme::palette(ui);
    let response = ui.interact(
        rect,
        Id::NULL.with(("window_button", button as u8)),
        Sense::click(),
    );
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
    let (icon, tooltip, command) = match button {
        WindowButton::Minimize => (
            fonts::MINIMIZE,
            "Minimize",
            ViewportCommand::Minimized(true),
        ),
        WindowButton::Maximize if is_maximized => {
            (fonts::RESTORE, "Restore", ViewportCommand::Maximized(false))
        }
        WindowButton::Maximize => (
            fonts::MAXIMIZE,
            "Maximize",
            ViewportCommand::Maximized(true),
        ),
        WindowButton::Close => (fonts::CLOSE, "Close", ViewportCommand::Close),
    };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(11.0),
        palette.text,
    );
    if response.on_hover_text(tooltip).clicked() {
        ui.ctx().send_viewport_cmd(command);
    }
}

/// Invisible resize handles along the window's edges, and a thin outline, unless maximized.
pub fn resize_edges(ctx: &egui::Context) {
    if maximized(ctx) || fullscreen(ctx) {
        return;
    }
    let window = ctx.content_rect();
    let bar = Rect::from_min_size(window.min, vec2(window.width(), HEIGHT));
    let hovered_button = ctx.pointer_hover_pos().and_then(|pointer| {
        button_rects(bar)
            .into_iter()
            .map(|(_, rect)| rect)
            .find(|rect| rect.contains(pointer))
    });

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
mod tests {
    use super::*;

    #[test]
    fn buttons_are_right_aligned_in_order() {
        let bar = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, HEIGHT));
        let [
            (minimize, minimize_rect),
            (maximize, maximize_rect),
            (close, close_rect),
        ] = button_rects(bar);
        assert_eq!(
            (minimize, maximize, close),
            (
                WindowButton::Minimize,
                WindowButton::Maximize,
                WindowButton::Close
            )
        );
        assert_eq!(close_rect.right(), 800.0 - BUTTON_PADDING);
        assert!(minimize_rect.right() < maximize_rect.left());
        assert!(maximize_rect.right() < close_rect.left());
        assert_eq!(close_rect.center().y, HEIGHT / 2.0);
    }

    #[test]
    fn resize_zones_cover_each_border_without_overlap() {
        let window = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let zones = resize_zones(window);
        let find = |point| {
            zones
                .iter()
                .filter(|(rect, _)| rect.contains(point))
                .map(|(_, direction)| *direction)
                .collect::<Vec<_>>()
        };
        assert_eq!(find(pos2(400.0, 1.0)), [ResizeDirection::North]);
        assert_eq!(find(pos2(400.0, 599.0)), [ResizeDirection::South]);
        assert_eq!(find(pos2(1.0, 300.0)), [ResizeDirection::West]);
        assert_eq!(find(pos2(799.0, 300.0)), [ResizeDirection::East]);
        assert_eq!(find(pos2(1.0, 1.0)), [ResizeDirection::NorthWest]);
        assert_eq!(find(pos2(799.0, 599.0)), [ResizeDirection::SouthEast]);
        assert!(find(pos2(400.0, 300.0)).is_empty());
    }
}
