//! Context menu rows as 2.x's: an icon column, padded labels, uppercase group headers.

use egui::containers::menu::{MenuState, SubMenu, SubMenuButton};
use egui::{Align2, FontId, Rect, Response, Sense, TextStyle, Ui, pos2, vec2};

use crate::{fonts, theme};

const ROW_HEIGHT: f32 = 26.0;
const PADDING_X: f32 = 12.0;
const ICON_WIDTH: f32 = 16.0;
const ICON_GAP: f32 = 8.0;
const ICON_SIZE: f32 = 13.0;
const ARROW_WIDTH: f32 = 14.0;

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
    row(ui, icon, label, enabled, tone, false)
}

/// A row opening a submenu of `content` on hover, with the label's icon and an arrow.
pub fn submenu<R>(ui: &mut Ui, label: impl AsRef<str>, content: impl FnOnce(&mut Ui) -> R) {
    let label = label.as_ref();
    let response = row(ui, icon_for(label), label, true, tone_for(label), true);
    SubMenu::new().show(ui, &response, content);
}

fn row(ui: &mut Ui, icon: &str, label: &str, enabled: bool, tone: Tone, opens: bool) -> Response {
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
    let arrow_width = if opens { ARROW_WIDTH } else { 0.0 };
    let desired = vec2(
        label_left + label_width + arrow_width + PADDING_X,
        ROW_HEIGHT,
    );
    let response = ui.allocate_response(desired, sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MenuItem, enabled, label));
    let rect = response.rect;
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let palette = theme::palette(ui);
    let painter = ui.painter();
    let is_open = opens
        && MenuState::from_ui(ui, |state, _| {
            state.open_item == Some(SubMenu::id_from_widget_id(response.id))
        });
    if enabled && (response.hovered() || is_open) {
        // Over the item spacing too, so neighbor rows' highlights touch.
        let gap = ui.spacing().item_spacing.y / 2.0;
        painter.rect_filled(rect.expand2(vec2(0.0, gap)), 4.0, palette.row_hover);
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
    if opens {
        let arrow = Rect::from_center_size(
            pos2(
                rect.right() - PADDING_X - ARROW_WIDTH / 2.0,
                rect.center().y,
            ),
            vec2(ARROW_WIDTH, ARROW_WIDTH),
        );
        painter.add(SubMenuButton::arrow_shape(arrow, color));
    }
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

/// An item whose icon and color follow from its label, as 2.x's menus.
pub fn button(ui: &mut Ui, label: impl AsRef<str>) -> Response {
    button_enabled(ui, true, label)
}

pub fn button_enabled(ui: &mut Ui, enabled: bool, label: impl AsRef<str>) -> Response {
    let label = label.as_ref();
    item(ui, icon_for(label), label, enabled, tone_for(label))
}

/// 2.x's icon for an item, from the verb its label starts with.
pub fn icon_for(label: &str) -> &'static str {
    let label = label.to_lowercase();
    let starts = |prefixes: &[&str]| prefixes.iter().any(|prefix| label.starts_with(prefix));
    if starts(&["interactive"]) {
        fonts::LIST_OL
    } else if starts(&["fast-forward", "fast forward"]) {
        fonts::FORWARD
    } else if starts(&["cherry"]) {
        fonts::HAND_GRAB
    } else if starts(&["switch to worktree", "create worktree"]) {
        fonts::TREE
    } else if starts(&["checkout", "switch"]) {
        fonts::SIGN_IN
    } else if starts(&["copy"]) {
        fonts::COPY
    } else if starts(&["create tag"]) {
        fonts::TAG
    } else if starts(&["create", "new", "stage", "add"]) {
        fonts::PLUS
    } else if starts(&["unstage"]) {
        fonts::MINUS
    } else if starts(&["delete", "remove", "drop", "discard", "prune"]) {
        fonts::TRASH
    } else if starts(&["edit", "rename", "annotate", "reword", "amend"]) {
        fonts::PENCIL
    } else if starts(&["fetch", "pull"]) {
        fonts::CLOUD_DOWNLOAD
    } else if starts(&["push"]) {
        fonts::CLOUD_UPLOAD
    } else if starts(&["merge"]) {
        fonts::COMPRESS
    } else if starts(&["rebase"]) {
        fonts::CODE_FORK
    } else if starts(&["squash"]) {
        fonts::CUT
    } else if starts(&["set upstream", "unset upstream"]) {
        fonts::LINK
    } else if starts(&["apply"]) {
        fonts::DOWNLOAD
    } else if starts(&["pop"]) {
        fonts::LEVEL_DOWN
    } else if starts(&["move"]) && label.contains("up") {
        fonts::ARROW_UP
    } else if starts(&["move"]) {
        fonts::ARROW_DOWN
    } else if starts(&["revert", "restore", "reset", "undo"]) {
        fonts::UNDO
    } else if starts(&["blame"]) {
        fonts::USER
    } else if starts(&["file history", "history"]) {
        fonts::HISTORY
    } else if starts(&["show in folder", "reveal"]) {
        fonts::FOLDER_OPEN
    } else if starts(&["open"]) {
        fonts::EXTERNAL_LINK
    } else if starts(&["ignore"]) {
        fonts::EYE_SLASH
    } else if starts(&["paste"]) {
        fonts::PASTE
    } else if starts(&["clear"]) {
        fonts::ERASER
    } else if starts(&["kill"]) {
        fonts::CLOSE
    } else {
        ""
    }
}

/// Red for an item destroying work, the warning color for one predicted to conflict.
pub fn tone_for(label: &str) -> Tone {
    let label = label.to_lowercase();
    let destroys = ["delete", "remove", "drop", "discard", "kill", "hard:"];
    if destroys.iter().any(|prefix| label.starts_with(prefix)) {
        Tone::Danger
    } else if label.contains("conflicting file") {
        Tone::Warning
    } else {
        Tone::Normal
    }
}

#[cfg(test)]
mod tests;
