//! The loader shown while git runs: a tiny commit graph whose commits fade in and out in turn, the whole fading in and out,
//! floating over a soft blurred backdrop.

use egui::emath::easing;
use egui::{
    Color32, CornerRadius, Id, LayerId, Order, Pos2, Rect, Response, Sense, Shadow, Stroke, Ui,
    pos2, vec2,
};

use crate::log_table::graph::{EDGE_WIDTH, lane_color};
use crate::theme;

const COMMIT_COUNT: usize = 3;
/// Every size of the loader, its lines and dots included.
const SCALE: f32 = 1.3;
const COMMIT_GAP: f32 = 14.0 * SCALE;
const COMMIT_RADIUS: f32 = 3.5 * SCALE;
const PULSE_LENGTH: f32 = 6.0 * SCALE;
const STEP_S: f64 = 0.4;
const CYCLE_S: f64 = STEP_S * COMMIT_COUNT as f64;
const RISE_S: f64 = 0.15;
const FALL_S: f64 = 0.6;
const REST_OPACITY: f32 = 0.25;
const LANE_OPACITY: f32 = 0.3;
const FADE_S: f32 = 0.3;
/// A dot darker than this, e.g. Submarine's deep blue, is mixed with `DARK_DOT_WHITE_SHARE` of white.
const DARK_DOT_LUMINANCE: f32 = 0.15;
const DARK_DOT_WHITE_SHARE: f32 = 0.3;
/// The backdrop's margin around the graph, then how far its edge blurs out.
const BACKDROP_MARGIN: f32 = 6.0;
const BACKDROP_BLUR: u8 = 12;
const BACKDROP_OPACITY: f32 = 0.9;

/// The loader centered on `center`, above everything, while `is_running` and while it fades out after; `None` once
/// faded out.
pub fn show(ui: &Ui, center: Pos2, is_running: bool) -> Option<Response> {
    let id = Id::NULL.with("running_graph");
    let fade = ui.ctx().animate_bool_with_time(id, is_running, FADE_S);
    if fade == 0.0 {
        return None;
    }
    ui.ctx().request_repaint();
    let time_s = ui.input(|input| input.time);
    let rect = Rect::from_center_size(center, vec2(40.0, 16.0) * SCALE);
    let response = ui.interact(rect, id, Sense::hover());
    let palette = theme::palette(ui);
    let lane_base = palette.lane_base;
    let painter = ui.ctx().layer_painter(LayerId::new(Order::Foreground, id));
    // A pill of the toolbar's color, its edge blurred, so tabs under it don't show through the graph.
    let backdrop = rect.expand(BACKDROP_MARGIN);
    let backdrop_color = palette.chrome.gamma_multiply(BACKDROP_OPACITY * fade);
    let shadow = Shadow {
        offset: [0, 0],
        blur: BACKDROP_BLUR,
        spread: 0,
        color: backdrop_color,
    };
    painter.add(shadow.as_shape(backdrop, CornerRadius::same(u8::MAX)));
    painter.rect_filled(backdrop, CornerRadius::same(u8::MAX), backdrop_color);
    let commit_x = |index: usize| {
        rect.center().x + (index as f32 - (COMMIT_COUNT - 1) as f32 / 2.0) * COMMIT_GAP
    };
    let y = rect.center().y;
    // Edges stop at the commits' rims, so they don't show through the translucent dots.
    let lane_stroke = Stroke::new(
        EDGE_WIDTH * SCALE,
        lane_color(0, lane_base).gamma_multiply(LANE_OPACITY * fade),
    );
    for edge in 0..COMMIT_COUNT - 1 {
        let (left, right) = (
            commit_x(edge) + COMMIT_RADIUS,
            commit_x(edge + 1) - COMMIT_RADIUS,
        );
        painter.line_segment([pos2(left, y), pos2(right, y)], lane_stroke);
    }
    if let Some((edge, progress, opacity)) = pulse(time_s) {
        let center = commit_x(edge) + progress * COMMIT_GAP;
        let left = (center - PULSE_LENGTH / 2.0).max(commit_x(edge) + COMMIT_RADIUS);
        let right = (center + PULSE_LENGTH / 2.0).min(commit_x(edge + 1) - COMMIT_RADIUS);
        if left < right {
            let color = dot_color(edge + 1, lane_base).gamma_multiply(opacity * fade);
            painter.line_segment(
                [pos2(left, y), pos2(right, y)],
                Stroke::new(EDGE_WIDTH * SCALE, color),
            );
        }
    }
    for index in 0..COMMIT_COUNT {
        let opacity = commit_opacity(time_s, index) * fade;
        let color = dot_color(index, lane_base).gamma_multiply(opacity);
        painter.circle_filled(pos2(commit_x(index), y), COMMIT_RADIUS, color);
    }
    Some(response)
}

/// A commit's lane color, lightened a bit when too dark to show on the toolbar.
fn dot_color(index: usize, lane_base: Color32) -> Color32 {
    let color = lane_color(index, lane_base);
    let linear = egui::Rgba::from(color);
    let luminance = 0.2126 * linear.r() + 0.7152 * linear.g() + 0.0722 * linear.b();
    if luminance < DARK_DOT_LUMINANCE {
        color.lerp_to_gamma(Color32::WHITE, DARK_DOT_WHITE_SHARE)
    } else {
        color
    }
}

/// A commit's opacity: rises to 1 when lit, its step in the cycle, then eases back to rest.
fn commit_opacity(time_s: f64, index: usize) -> f32 {
    let age_s = (time_s - index as f64 * STEP_S).rem_euclid(CYCLE_S);
    let lit = if age_s < RISE_S {
        easing::cubic_in_out((age_s / RISE_S) as f32)
    } else if age_s < RISE_S + FALL_S {
        1.0 - easing::cubic_out(((age_s - RISE_S) / FALL_S) as f32)
    } else {
        0.0
    };
    REST_OPACITY + (1.0 - REST_OPACITY) * lit
}

/// The edge the pulse glides along, how far along it, and its opacity, clear at both ends; none on the last step.
fn pulse(time_s: f64) -> Option<(usize, f32, f32)> {
    let phase_s = time_s.rem_euclid(CYCLE_S);
    let edge = (phase_s / STEP_S) as usize;
    if edge >= COMMIT_COUNT - 1 {
        return None;
    }
    let progress = ((phase_s - edge as f64 * STEP_S) / STEP_S) as f32;
    Some((edge, progress, (progress * std::f32::consts::PI).sin()))
}

#[cfg(test)]
mod tests;
