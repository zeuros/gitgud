//! Context menu rows as 2.x's: an icon column, padded labels, uppercase group headers.

use egui::{Align2, FontId, Response, Sense, TextStyle, Ui, pos2, vec2};

use crate::theme;

const ROW_HEIGHT: f32 = 30.0;
const PADDING_X: f32 = 12.0;
const ICON_WIDTH: f32 = 16.0;
const ICON_GAP: f32 = 8.0;
const ICON_SIZE: f32 = 13.0;

/// An item's text color, as 2.x's menu item classes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Normal,
    /// Predicted to conflict.
    Warning,
    /// Destroys work.
    Danger,
}

/// A clickable row: `icon`, a Font Awesome glyph or "", then `label`. Fills the menu's width.
pub fn item(ui: &mut Ui, icon: &str, label: &str, enabled: bool, tone: Tone) -> Response {
    let font = TextStyle::Button.resolve(ui.style());
    let label_left = PADDING_X + ICON_WIDTH + ICON_GAP;
    let label_width = ui.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(label.into(), font.clone(), Default::default())
            .size()
            .x
    });
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let desired = vec2(label_left + label_width + PADDING_X, ROW_HEIGHT);
    let response = ui.allocate_response(desired, sense);
    let rect = response.rect;
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let palette = theme::palette(ui);
    let painter = ui.painter();
    if enabled && response.hovered() {
        painter.rect_filled(rect, 4.0, palette.row_hover);
    }
    let color = match tone {
        _ if !enabled => palette.text_muted,
        Tone::Normal => palette.text_strong,
        Tone::Warning => palette.warning,
        Tone::Danger => palette.danger,
    };
    let icon_center = pos2(rect.left() + PADDING_X + ICON_WIDTH / 2.0, rect.center().y);
    painter.text(
        icon_center,
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(ICON_SIZE),
        color,
    );
    let label_pos = pos2(rect.left() + label_left, rect.center().y);
    painter.text(label_pos, Align2::LEFT_CENTER, label, font, color);
    response
}

/// A group's title: small, uppercase, muted, with an optional icon.
pub fn header(ui: &mut Ui, icon: &str, title: &str) {
    let palette = theme::palette(ui);
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(PADDING_X);
        if !icon.is_empty() {
            ui.label(
                egui::RichText::new(icon)
                    .size(11.0)
                    .color(palette.text_muted),
            );
        }
        let text = egui::RichText::new(title.to_uppercase())
            .size(11.0)
            .extra_letter_spacing(0.6)
            .color(palette.text_muted);
        ui.label(text);
    });
    ui.add_space(2.0);
}

/// A separator line with room above and below.
pub fn separator(ui: &mut Ui) {
    ui.add(egui::Separator::default().spacing(12.0));
}
