//! Colors, text sizes, spacing and radii, light and dark, taken from the 2.x app's
//! `variables.scss` and PrimeNG preset (`gitgud-preset.ts`, Aura).

use egui::{Color32, CornerRadius, FontFamily, FontId, Margin, Stroke, TextStyle, Theme, Vec2};

/// Every color the views draw with, for one theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// The window's background.
    pub background: Color32,
    /// Toolbar and tab strip.
    pub chrome: Color32,
    /// Dialogs, menus and other floating panels.
    pub surface: Color32,
    /// Text fields.
    pub field: Color32,
    pub text: Color32,
    pub text_muted: Color32,
    /// Text under the pointer.
    pub text_strong: Color32,
    pub border: Color32,
    /// Lines between panels.
    pub separator: Color32,
    pub primary: Color32,
    pub primary_hover: Color32,
    /// Text on a primary fill.
    pub primary_text: Color32,
    pub row_hover: Color32,
    pub row_selected: Color32,
    /// The commit author's card and its text.
    pub identity_card: Color32,
    pub identity_text: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub diff_added_line: Color32,
    pub diff_removed_line: Color32,
    pub diff_added_word: Color32,
    pub diff_removed_word: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// `#rrggbbaa`.
const fn rgba(hex: u32) -> Color32 {
    Color32::from_rgba_unmultiplied_const(
        (hex >> 24) as u8,
        (hex >> 16) as u8,
        (hex >> 8) as u8,
        hex as u8,
    )
}

pub const LIGHT: Palette = Palette {
    background: rgb(0xf5f4f8),
    chrome: rgb(0xeeedf3),
    surface: rgb(0xffffff),
    field: rgb(0xffffff),
    text: rgb(0x333333),
    text_muted: rgba(0x0000_0080),
    text_strong: rgb(0x111111),
    border: rgba(0x8e4e_8c2e),
    separator: rgba(0x8e4e_8c1a),
    primary: rgb(0x8e4e8c),
    primary_hover: rgb(0x774477),
    primary_text: rgb(0xffffff),
    row_hover: rgba(0x8e4e_8c14),
    row_selected: rgba(0x8e4e_8c2e),
    identity_card: rgba(0xe4e4_e780),
    identity_text: rgb(0x555555),
    success: rgb(0x22c55e),
    warning: rgb(0xc44b00),
    danger: rgb(0xef4444),
    diff_added_line: rgba(0xd4f0_da30),
    diff_removed_line: rgba(0xf8da_da30),
    diff_added_word: rgba(0xc8f0_d040),
    diff_removed_word: rgba(0xf8d0_d040),
};

pub const DARK: Palette = Palette {
    background: rgb(0x1c1e23),
    chrome: rgb(0x1e1c28),
    surface: rgb(0x2c2d37),
    field: rgb(0x1f2025),
    text: rgb(0xbfbfbf),
    text_muted: rgba(0xffff_ff99),
    text_strong: rgb(0xe5e5e5),
    border: rgba(0x5041_5f73),
    separator: rgba(0xaa91_c31a),
    primary: rgb(0xce93d8),
    primary_hover: rgb(0xba68c8),
    primary_text: rgb(0xffffff),
    row_hover: rgba(0xce93_d81c),
    row_selected: rgba(0x755a_975c),
    identity_card: rgba(0x4230_4573),
    identity_text: rgb(0xadadad),
    success: rgb(0x4ade80),
    warning: rgb(0xffb07a),
    danger: rgb(0xf87171),
    diff_added_line: rgba(0x2a6a_3a38),
    diff_removed_line: rgba(0x6a2a_2a38),
    diff_added_word: rgba(0x2a6a_3a60),
    diff_removed_word: rgba(0x6a2a_2a60),
};

pub const BODY_SIZE: f32 = 14.0;

/// The palette of the theme `ui` is drawn with.
pub fn palette(ui: &egui::Ui) -> &'static Palette {
    if ui.visuals().dark_mode {
        &DARK
    } else {
        &LIGHT
    }
}

/// Installs the light and dark styles; egui picks one from the theme preference, the system's by default.
pub fn apply(ctx: &egui::Context) {
    ctx.set_style_of(Theme::Light, style(false));
    ctx.set_style_of(Theme::Dark, style(true));
}

/// The egui theme a setting picks: the dark variants share the dark palette.
pub fn preference(theme: gitgud_core::settings::Theme) -> egui::ThemePreference {
    use gitgud_core::settings::Theme as SettingsTheme;
    match theme {
        SettingsTheme::System => egui::ThemePreference::System,
        SettingsTheme::Light => egui::ThemePreference::Light,
        SettingsTheme::Dark
        | SettingsTheme::Forest
        | SettingsTheme::Submarine
        | SettingsTheme::Darcula
        | SettingsTheme::Ember => egui::ThemePreference::Dark,
    }
}

/// The whole style for one theme.
pub fn style(dark: bool) -> egui::Style {
    let palette = if dark { &DARK } else { &LIGHT };
    let text_styles = [
        (
            TextStyle::Heading,
            FontId::new(18.0, FontFamily::Proportional),
        ),
        (
            TextStyle::Body,
            FontId::new(BODY_SIZE, FontFamily::Proportional),
        ),
        (
            TextStyle::Button,
            FontId::new(BODY_SIZE, FontFamily::Proportional),
        ),
        (
            TextStyle::Small,
            FontId::new(12.0, FontFamily::Proportional),
        ),
        (
            TextStyle::Monospace,
            FontId::new(13.0, FontFamily::Monospace),
        ),
    ];

    let mut spacing = egui::style::Spacing {
        item_spacing: Vec2::new(8.0, 6.0),
        button_padding: Vec2::new(10.0, 5.0),
        interact_size: Vec2::new(40.0, 26.0),
        menu_margin: Margin::same(4),
        window_margin: Margin::same(16),
        ..Default::default()
    };
    spacing.scroll.bar_width = 6.0;
    spacing.scroll.floating = true;

    egui::Style {
        text_styles: text_styles.into(),
        spacing,
        visuals: visuals(palette, dark),
        ..Default::default()
    }
}

fn visuals(palette: &Palette, dark: bool) -> egui::Visuals {
    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.panel_fill = palette.background;
    visuals.window_fill = palette.surface;
    visuals.window_stroke = Stroke::new(1.0, palette.border);
    visuals.extreme_bg_color = palette.field;
    visuals.faint_bg_color = palette.chrome;
    visuals.code_bg_color = palette.field;
    visuals.override_text_color = Some(palette.text);
    visuals.weak_text_color = Some(palette.text_muted);
    visuals.hyperlink_color = palette.primary;
    visuals.warn_fg_color = palette.warning;
    visuals.error_fg_color = palette.danger;
    visuals.selection.bg_fill = palette.row_selected;
    visuals.selection.stroke = Stroke::new(1.0, palette.primary);
    visuals.window_corner_radius = CornerRadius::same(12);
    visuals.menu_corner_radius = CornerRadius::same(6);

    let radius = CornerRadius::same(6);
    let widgets = &mut visuals.widgets;
    widgets.noninteractive.bg_fill = palette.surface;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, palette.separator);
    widgets.noninteractive.fg_stroke = Stroke::new(1.0, palette.text);
    widgets.noninteractive.corner_radius = radius;
    for (state, fill, text) in [
        (&mut widgets.inactive, Color32::TRANSPARENT, palette.text),
        (&mut widgets.hovered, palette.row_hover, palette.text_strong),
        (
            &mut widgets.active,
            palette.row_selected,
            palette.text_strong,
        ),
        (&mut widgets.open, palette.row_hover, palette.text_strong),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0, palette.border);
        state.fg_stroke = Stroke::new(1.0, text);
        state.corner_radius = radius;
        state.expansion = 0.0;
    }
    visuals
}
