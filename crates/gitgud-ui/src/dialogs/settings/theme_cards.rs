//! The theme picker: a grid of cards, each a miniature of its theme, as 2.x's.

use egui::{
    Color32, CornerRadius, FontId, Painter, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};
use gitgud_core::settings::Theme;

const THEMES: [(Theme, &str); 7] = [
    (Theme::System, "System"),
    (Theme::Light, "Light"),
    (Theme::Dark, "Dark"),
    (Theme::Forest, "Forest"),
    (Theme::Submarine, "Submarine"),
    (Theme::Darcula, "Darcula"),
    (Theme::Ember, "Ember"),
];
const COLUMNS: usize = 3;
const GAP: f32 = 8.0;
const PADDING: f32 = 8.0;
const PREVIEW_HEIGHT: f32 = 52.0;
const LABEL_SIZE: f32 = 11.0;
const SELECTED_COLOR: Color32 = Color32::from_rgb(0x4a, 0x9e, 0xff);

/// A theme's miniature: background, side panel, accent and text lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PreviewColors {
    pub background: Color32,
    pub panel: Color32,
    pub accent: Color32,
    pub line: Color32,
}

const fn rgba(red: u8, green: u8, blue: u8, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied_const(red, green, blue, (alpha * 255.0) as u8)
}

/// The palettes' background, side panel, accent and text colors; `None` for System, drawn half light, half dark.
pub fn preview_colors(theme: Theme) -> Option<PreviewColors> {
    let (background, panel, accent, line) = match theme {
        Theme::System => return None,
        Theme::Light => (
            Color32::from_rgb(0xf5, 0xf4, 0xf8),
            Color32::from_rgb(0xee, 0xed, 0xf3),
            Color32::from_rgb(0x8e, 0x4e, 0x8c),
            rgba(80, 60, 100, 0.22),
        ),
        Theme::Dark => (
            Color32::from_rgb(0x1c, 0x1e, 0x23),
            Color32::from_rgb(0x18, 0x19, 0x1e),
            Color32::from_rgb(0xce, 0x93, 0xd8),
            rgba(160, 150, 180, 0.35),
        ),
        Theme::Forest => (
            Color32::from_rgb(0x2d, 0x35, 0x3b),
            Color32::from_rgb(0x27, 0x2e, 0x33),
            Color32::from_rgb(0xa7, 0xc0, 0x80),
            rgba(167, 192, 128, 0.28),
        ),
        Theme::Submarine => (
            Color32::from_rgb(0x1c, 0x1e, 0x23),
            Color32::from_rgb(0x19, 0x1b, 0x1f),
            Color32::from_rgb(0x29, 0xb6, 0xd8),
            rgba(80, 165, 195, 0.28),
        ),
        Theme::Darcula => (
            Color32::from_rgb(0x1e, 0x1f, 0x22),
            Color32::from_rgb(0x2b, 0x2d, 0x30),
            Color32::from_rgb(0xff, 0xc6, 0x6d),
            rgba(188, 190, 196, 0.32),
        ),
        Theme::Ember => (
            Color32::from_rgb(0x28, 0x28, 0x28),
            Color32::from_rgb(0x1d, 0x20, 0x21),
            Color32::from_rgb(0xfa, 0xbd, 0x2f),
            rgba(235, 219, 178, 0.30),
        ),
    };
    Some(PreviewColors {
        background,
        panel,
        accent,
        line,
    })
}

/// Draws the cards; a click picks the theme. Returns whether it changed.
pub fn show(ui: &mut Ui, theme: &mut Theme) -> bool {
    let previous = *theme;
    let width = ui.available_width();
    let card_width = (width - GAP * (COLUMNS - 1) as f32) / COLUMNS as f32;
    let card_height = PADDING * 2.0 + PREVIEW_HEIGHT + 6.0 + LABEL_SIZE + 4.0;
    let rows = THEMES.len().div_ceil(COLUMNS);
    let (grid, _) = ui.allocate_exact_size(
        vec2(width, rows as f32 * card_height + (rows - 1) as f32 * GAP),
        Sense::hover(),
    );
    for (index, (card_theme, label)) in THEMES.into_iter().enumerate() {
        let top_left = grid.min
            + vec2(
                (index % COLUMNS) as f32 * (card_width + GAP),
                (index / COLUMNS) as f32 * (card_height + GAP),
            );
        let rect = Rect::from_min_size(top_left, vec2(card_width, card_height));
        let response = ui.interact(
            rect,
            ui.scope_id().with(("theme_card", index)),
            Sense::click(),
        );
        if response.clicked() {
            *theme = card_theme;
        }
        draw_card(
            ui,
            rect,
            card_theme,
            label,
            *theme == card_theme,
            response.hovered(),
        );
    }
    *theme != previous
}

fn draw_card(ui: &Ui, rect: Rect, theme: Theme, label: &str, selected: bool, hovered: bool) {
    let painter = ui.painter();
    let fill = Color32::from_white_alpha(if hovered { 20 } else { 10 });
    let border = if selected {
        SELECTED_COLOR
    } else {
        Color32::TRANSPARENT
    };
    painter.rect(
        rect,
        CornerRadius::same(10),
        fill,
        Stroke::new(2.0, border),
        StrokeKind::Inside,
    );
    let preview = Rect::from_min_size(
        rect.min + vec2(PADDING, PADDING),
        vec2(rect.width() - 2.0 * PADDING, PREVIEW_HEIGHT),
    );
    match preview_colors(theme) {
        Some(colors) => draw_preview(painter, preview, colors),
        None => {
            let (light, dark) = preview.split_left_right_at_fraction(0.5);
            let light_colors = preview_colors(Theme::Light).unwrap_or_else(|| unreachable!());
            let dark_colors = preview_colors(Theme::Dark).unwrap_or_else(|| unreachable!());
            draw_preview(&painter.with_clip_rect(light), preview, light_colors);
            draw_preview(&painter.with_clip_rect(dark), preview, dark_colors);
        }
    }
    let label_color = if selected {
        SELECTED_COLOR
    } else {
        ui.visuals().weak_text_color()
    };
    painter.text(
        pos2(rect.center().x, preview.bottom() + 6.0),
        egui::Align2::CENTER_TOP,
        label,
        FontId::proportional(LABEL_SIZE),
        label_color,
    );
}

fn draw_preview(painter: &Painter, rect: Rect, colors: PreviewColors) {
    painter.rect_filled(rect, CornerRadius::same(6), colors.background);
    let (panel, content) = rect.split_left_right_at_fraction(0.24);
    let panel_radius = CornerRadius {
        nw: 6,
        sw: 6,
        ..CornerRadius::ZERO
    };
    painter.rect_filled(panel, panel_radius, colors.panel);
    let lines = [
        (0.82, colors.line),
        (0.68, colors.accent),
        (0.52, colors.line),
    ];
    let content = content.shrink2(vec2(7.0, 0.0));
    let first_y = content.center().y - 9.0;
    for (index, (share, color)) in lines.into_iter().enumerate() {
        let top = first_y + index as f32 * 9.0 - 1.5;
        let line = Rect::from_min_size(
            pos2(content.left(), top),
            vec2(content.width() * share, 3.0),
        );
        painter.rect_filled(line, CornerRadius::same(2), color);
    }
}

#[cfg(test)]
mod tests;
