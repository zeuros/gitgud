//! The new-tab page's background: the bonfire art, dimmed and flickering, under a vignette and a pulsing fire glow.

use std::f32::consts::TAU;
use std::time::Duration;

use egui::{
    Color32, ColorImage, Mesh, Pos2, Rect, Shape, TextureHandle, TextureOptions, Ui, Vec2, pos2,
    vec2,
};

const ART_IMAGE: &[u8] = include_bytes!("../../assets/images/welcome-screen.webp");
const FLICKER_PERIOD_SECONDS: f32 = 3.2;
const GLOW_PERIOD_SECONDS: f32 = 2.4;
const GLOW_SEGMENTS: usize = 48;
const FRAME_INTERVAL: Duration = Duration::from_millis(33);

/// Cream text, readable on the dark art whatever the theme.
pub const TEXT: Color32 = Color32::from_rgb(0xf3, 0xde, 0xb6);
pub const EMBER: Color32 = Color32::from_rgb(255, 118, 32);
/// The night blue under buttons and the recent list.
pub const PANEL: Color32 = Color32::from_rgba_premultiplied(5, 7, 22, 199);

#[derive(Default)]
pub struct Art {
    texture: Option<TextureHandle>,
}

/// Paints the background over `rect` and keeps it animating.
pub fn paint(ui: &Ui, art: &mut Art, rect: Rect) {
    let texture = art
        .texture
        .get_or_insert_with(|| load_texture(ui.ctx()))
        .clone();
    let time = ui.input(|input| input.time) as f32;
    let painter = ui.painter_at(rect);

    let brightness = 0.705 + 0.025 * (time * TAU / FLICKER_PERIOD_SECONDS).sin();
    let tint = Color32::from_gray((brightness * 255.0) as u8);
    painter.image(
        texture.id(),
        rect,
        cover_uv(texture.size_vec2(), rect.size()),
        tint,
    );

    let night = |alpha: f32| Color32::from_rgba_unmultiplied(4, 7, 24, (alpha * 255.0) as u8);
    let fade_end = rect.top() + rect.height() * 0.4;
    painter.add(vertical_gradient(
        Rect::from_x_y_ranges(rect.x_range(), rect.top()..=fade_end),
        night(0.28),
        Color32::TRANSPARENT,
    ));
    painter.add(vertical_gradient(
        Rect::from_x_y_ranges(rect.x_range(), fade_end..=rect.bottom()),
        Color32::TRANSPARENT,
        night(0.5),
    ));

    let pulse = 0.5 - 0.5 * (time * TAU / GLOW_PERIOD_SECONDS).cos();
    let glow_alpha = 0.45 + 0.4 * pulse;
    let glow_scale = 1.0 + 0.12 * pulse;
    painter.add(radial_glow(
        rect.center(),
        vec2(220.0, rect.height() * 0.4) * glow_scale,
        Color32::from_rgba_unmultiplied(255, 105, 18, (0.16 * glow_alpha * 255.0) as u8),
    ));
    ui.ctx().request_repaint_after(FRAME_INTERVAL);
}

fn load_texture(ctx: &egui::Context) -> TextureHandle {
    let rgba = image::load_from_memory(ART_IMAGE)
        .expect("bundled image decodes")
        .to_rgba8();
    let image = ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    );
    ctx.load_texture("welcome_art", image, TextureOptions::LINEAR)
}

/// The part of an image of `image_size` that covers `area_size` without stretching, centered.
pub fn cover_uv(image_size: Vec2, area_size: Vec2) -> Rect {
    let image_ratio = image_size.x / image_size.y;
    let area_ratio = area_size.x / area_size.y.max(1.0);
    let visible = if area_ratio > image_ratio {
        vec2(1.0, image_ratio / area_ratio)
    } else {
        vec2(area_ratio / image_ratio, 1.0)
    };
    Rect::from_center_size(pos2(0.5, 0.5), visible)
}

fn vertical_gradient(rect: Rect, top: Color32, bottom: Color32) -> Shape {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 3, 2);
    Shape::mesh(mesh)
}

/// An ellipse fading from `color` at its center to nothing at its edge.
fn radial_glow(center: Pos2, radius: Vec2, color: Color32) -> Shape {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, color);
    for segment in 0..GLOW_SEGMENTS {
        let angle = segment as f32 / GLOW_SEGMENTS as f32 * TAU;
        let edge = center + vec2(angle.cos() * radius.x, angle.sin() * radius.y);
        mesh.colored_vertex(edge, Color32::TRANSPARENT);
        let next = (segment + 1) % GLOW_SEGMENTS;
        mesh.add_triangle(0, segment as u32 + 1, next as u32 + 1);
    }
    Shape::mesh(mesh)
}

#[cfg(test)]
mod tests;
