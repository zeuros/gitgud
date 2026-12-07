//! The edges of resizable panels, drawn as 2.x's splitter gutters: a faded line, a primary band while hovered or dragged.

use egui::{Color32, LayerId, Mesh, Order, Pos2, Rect, Response, Ui, pos2};

use crate::theme;

/// The band's width while hovered or dragged, PrimeNG's gutter size.
const GUTTER_WIDTH: f32 = 4.0;
/// Where the line reaches full color, from each end, as a share of its length.
const FADE_SHARE: f32 = 0.15;

/// The side of its parent a panel sits on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// Paints the resizable edge of the panel `id_salt`, shown in `ui` as `panel`; its own separator line must be off.
pub fn paint(ui: &Ui, id_salt: &str, panel: &Response, side: Side) {
    let resize_id = ui.scope_id().with(id_salt).with("__resize");
    let active = ui
        .ctx()
        .read_response(resize_id)
        .is_some_and(|resize| resize.hovered() || resize.dragged());
    let palette = theme::palette(ui);
    let rect = panel.rect;
    let vertical = matches!(side, Side::Left | Side::Right);
    let edge = match side {
        Side::Left => rect.right(),
        Side::Right => rect.left(),
        Side::Top => rect.bottom(),
        Side::Bottom => rect.top(),
    };
    // Above the panels shown after this one, which would cover it.
    let painter = ui
        .ctx()
        .layer_painter(LayerId::new(Order::Middle, resize_id))
        .with_clip_rect(ui.clip_rect());
    if active {
        let half = GUTTER_WIDTH / 2.0;
        let band = if vertical {
            Rect::from_x_y_ranges(edge - half..=edge + half, rect.y_range())
        } else {
            Rect::from_x_y_ranges(rect.x_range(), edge - half..=edge + half)
        };
        painter.rect_filled(band, 0.0, palette.primary.gamma_multiply(0.45));
    } else {
        let (start, end) = if vertical {
            (pos2(edge, rect.top()), pos2(edge, rect.bottom()))
        } else {
            (pos2(rect.left(), edge), pos2(rect.right(), edge))
        };
        painter.add(faded_line(start, end, palette.separator));
    }
}

/// A 1px line from `start` to `end`, fading in from transparent at both ends.
pub fn faded_line(start: Pos2, end: Pos2, color: Color32) -> Mesh {
    let along = end - start;
    let across = along.normalized().rot90() * 0.5;
    let stops = [
        (0.0, Color32::TRANSPARENT),
        (FADE_SHARE, color),
        (1.0 - FADE_SHARE, color),
        (1.0, Color32::TRANSPARENT),
    ];
    let mut mesh = Mesh::default();
    for (share, stop_color) in stops {
        let point = start + along * share;
        mesh.colored_vertex(point - across, stop_color);
        mesh.colored_vertex(point + across, stop_color);
    }
    for quad in 0..stops.len() as u32 - 1 {
        let first = quad * 2;
        mesh.add_triangle(first, first + 1, first + 2);
        mesh.add_triangle(first + 1, first + 3, first + 2);
    }
    mesh
}

#[cfg(test)]
mod tests;
