//! Drawing a menu row: icon, label with its underlined letter, shortcut, submenu arrow; and running it from the keys.

use egui::containers::menu::{MenuState, SubMenu, SubMenuButton};
use egui::response::Flags;
use egui::text::LayoutJob;
use egui::{
    Align2, Color32, FontId, KeyboardShortcut, Rect, Response, Sense, Stroke, TextFormat,
    TextStyle, Ui, pos2, vec2,
};

use super::{Tone, keys};
use crate::theme;

const ROW_HEIGHT: f32 = 26.0;
pub(super) const PADDING_X: f32 = 12.0;
const ICON_WIDTH: f32 = 16.0;
const ICON_GAP: f32 = 8.0;
const ICON_SIZE: f32 = 13.0;
const ARROW_WIDTH: f32 = 14.0;
const SHORTCUT_GAP: f32 = 24.0;

/// What a row shows besides its label.
pub(super) struct RowLook<'a> {
    pub icon: &'a str,
    pub enabled: bool,
    pub tone: Tone,
    pub shortcut: Option<KeyboardShortcut>,
    pub opens_submenu: bool,
}

pub(super) fn row(ui: &mut Ui, label: &str, look: RowLook) -> Response {
    let font = TextStyle::Button.resolve(ui.style());
    let is_shortcut_pass = keys::is_shortcut_pass(ui);
    let mnemonic = if is_shortcut_pass {
        None
    } else {
        let reserved = keys::shortcut_letter(look.shortcut);
        keys::mnemonic(ui, label, reserved, look.enabled)
    };
    let shortcut_text = look
        .shortcut
        .map(|shortcut| ui.ctx().format_shortcut(&shortcut));
    let text_width = |ui: &Ui, text: &str| {
        ui.fonts_mut(|fonts| {
            fonts
                .layout_no_wrap(text.into(), font.clone(), Color32::PLACEHOLDER)
                .size()
                .x
        })
    };
    let label_left = PADDING_X + ICON_WIDTH + ICON_GAP;
    let label_width = text_width(ui, label);
    let shortcut_width = shortcut_text
        .as_deref()
        .map_or(0.0, |text| SHORTCUT_GAP + text_width(ui, text));
    let sense = if look.enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let arrow_width = if look.opens_submenu { ARROW_WIDTH } else { 0.0 };
    let desired = vec2(
        label_left + label_width + shortcut_width + arrow_width + PADDING_X,
        ROW_HEIGHT,
    );
    let mut response = ui.allocate_response(desired, sense);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::MenuItem, look.enabled, label));

    let is_typed = if is_shortcut_pass {
        look.shortcut
            .is_some_and(|shortcut| keys::take_shortcut(ui, shortcut))
    } else {
        mnemonic.is_some_and(|mnemonic| keys::take_typed_letter(ui, mnemonic.letter))
    };
    if look.enabled && is_typed {
        // A click not by the pointer: a submenu opens as from the keyboard, kept open whatever the pointer hovers.
        response.flags.insert(Flags::FAKE_PRIMARY_CLICKED);
        if !look.opens_submenu && !is_shortcut_pass {
            ui.close();
        }
    }

    let rect = response.rect;
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let palette = theme::palette(ui);
    let painter = ui.painter();
    let is_open = look.opens_submenu
        && MenuState::from_ui(ui, |state, _| {
            state.open_item == Some(SubMenu::id_from_widget_id(response.id))
        });
    if look.enabled && (response.hovered() || is_open) {
        // Over the item spacing too, so neighbor rows' highlights touch.
        let gap = ui.spacing().item_spacing.y / 2.0;
        painter.rect_filled(rect.expand2(vec2(0.0, gap)), 4.0, palette.row_hover);
    }
    let color = match look.tone {
        _ if !look.enabled => palette.text_muted,
        Tone::Normal => palette.text_strong,
        Tone::Warning => palette.warning,
        Tone::Danger => palette.danger,
    };
    let icon_center = pos2(rect.left() + PADDING_X + ICON_WIDTH / 2.0, rect.center().y);
    painter.text(
        icon_center,
        Align2::CENTER_CENTER,
        look.icon,
        FontId::proportional(ICON_SIZE),
        color,
    );
    let underlined_index = mnemonic.and_then(|mnemonic| mnemonic.char_index);
    let galley = painter.layout_job(underlined_label(label, underlined_index, &font, color));
    let label_pos = pos2(
        rect.left() + label_left,
        rect.center().y - galley.size().y / 2.0,
    );
    painter.galley(label_pos, galley, color);
    if let Some(text) = shortcut_text {
        painter.text(
            pos2(rect.right() - PADDING_X - arrow_width, rect.center().y),
            Align2::RIGHT_CENTER,
            text,
            font,
            palette.text_muted,
        );
    }
    if look.opens_submenu {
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

/// The label with its character at `underlined_index` underlined.
fn underlined_label(
    label: &str,
    underlined_index: Option<usize>,
    font: &FontId,
    color: Color32,
) -> LayoutJob {
    let format = |underline| TextFormat {
        font_id: font.clone(),
        color,
        underline,
        ..Default::default()
    };
    let mut job = LayoutJob::default();
    let underlined = underlined_index.and_then(|index| label.char_indices().nth(index));
    let Some((start, character)) = underlined else {
        job.append(label, 0.0, format(Stroke::NONE));
        return job;
    };
    let end = start + character.len_utf8();
    job.append(&label[..start], 0.0, format(Stroke::NONE));
    job.append(&label[start..end], 0.0, format(Stroke::new(1.0, color)));
    job.append(&label[end..], 0.0, format(Stroke::NONE));
    job
}
