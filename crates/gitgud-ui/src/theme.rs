//! Colors, text sizes, spacing and radii, light, dark and the dark variants, taken from the 2.x app's
//! `variables.scss` and PrimeNG preset (`gitgud-preset.ts`, Aura).

use egui::{
    Color32, CornerRadius, FontFamily, FontId, Margin, Shadow, Stroke, TextStyle, Theme, Vec2,
};
use gitgud_core::settings::Theme as SettingsTheme;

/// Every color the views draw with, for one theme.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    /// The window's background.
    pub background: Color32,
    /// Toolbar and tab strip.
    pub chrome: Color32,
    /// The left panel and the commit section.
    pub side_panel: Color32,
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
    /// A scrollbar's thumb, then under the pointer or dragged.
    pub scrollbar_thumb: Color32,
    pub scrollbar_thumb_hover: Color32,
    /// The graph's first lane color, hue-rotated for the others.
    pub lane_base: Color32,
    /// Under a commit's avatar.
    pub avatar_ring: Color32,
    /// The glow around the graph's nodes.
    pub node_shadow: Shadow,
    /// A branch or tag chip in the log, hue-rotated like its lane.
    pub chip_fill: Color32,
    pub chip_border: Color32,
    pub chip_shadow: Shadow,
}

const fn node_shadow(blur: u8, color: Color32) -> Shadow {
    Shadow {
        offset: [0, 0],
        blur,
        spread: 0,
        color,
    }
}

const fn drop_shadow(offset_y: i8, blur: u8, color: Color32) -> Shadow {
    Shadow {
        offset: [0, offset_y],
        blur,
        spread: 0,
        color,
    }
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
    side_panel: rgb(0xefeef4),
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
    scrollbar_thumb: rgb(0xccb1cd),
    scrollbar_thumb_hover: rgb(0x8e4e8c),
    lane_base: rgb(0xb790b7),
    avatar_ring: rgb(0xede9f4),
    node_shadow: node_shadow(2, rgba(0x0000_001a)),
    chip_fill: rgba(0xe1d2_ebeb),
    chip_border: rgba(0x8e4e_8c73),
    chip_shadow: drop_shadow(1, 4, rgba(0x0000_001f)),
};

pub const DARK: Palette = Palette {
    background: rgb(0x1c1e23),
    chrome: rgb(0x1e1c28),
    side_panel: rgb(0x18191e),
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
    scrollbar_thumb: rgb(0x634d6b),
    scrollbar_thumb_hover: rgb(0xce93d8),
    lane_base: rgb(0xbc87c6),
    avatar_ring: rgb(0x29262c),
    node_shadow: node_shadow(10, rgba(0x0000_00cc)),
    chip_fill: rgba(0x4230_45e6),
    chip_border: rgba(0x7757_7ee6),
    chip_shadow: drop_shadow(0, 10, rgba(0x0000_00cc)),
};

/// Everforest dark.
pub const FOREST: Palette = Palette {
    background: rgb(0x2d353b),
    chrome: rgb(0x232a2e),
    side_panel: rgb(0x272e33),
    surface: rgb(0x343f44),
    field: rgb(0x232a2e),
    text: rgb(0xd3c6aa),
    text_strong: rgb(0xe6dcc4),
    border: rgba(0x4f58_5eb3),
    separator: rgba(0xa7c0_801a),
    primary: rgb(0xa7c080),
    primary_hover: rgb(0x93b259),
    primary_text: rgb(0x232a2e),
    row_hover: rgba(0xa7c0_801a),
    row_selected: rgba(0xa7c0_8033),
    identity_card: rgba(0x3d48_4db3),
    identity_text: rgb(0x9da9a0),
    success: rgb(0xa7c080),
    warning: rgb(0xdbbc7f),
    danger: rgb(0xe67e80),
    scrollbar_thumb: rgb(0x4f5b58),
    scrollbar_thumb_hover: rgb(0xa7c080),
    lane_base: rgb(0xa7c080),
    avatar_ring: rgb(0x343f44),
    chip_fill: rgba(0x3d48_4deb),
    chip_border: rgba(0xa7c0_809e),
    ..DARK
};

/// Neutral grey under a sonar cyan.
pub const SUBMARINE: Palette = Palette {
    background: rgb(0x1c1e23),
    chrome: rgb(0x16181c),
    side_panel: rgb(0x191b1f),
    surface: rgb(0x262930),
    field: rgb(0x16181c),
    border: rgba(0x2c5a_6e80),
    separator: rgba(0x3caa_d71a),
    primary: rgb(0x29b6d8),
    primary_hover: rgb(0x1da0c0),
    primary_text: rgb(0x020d16),
    row_hover: rgba(0x28b6_d21a),
    row_selected: rgba(0x28b6_d233),
    identity_card: rgba(0x2630_3a73),
    scrollbar_thumb: rgb(0x215b6b),
    scrollbar_thumb_hover: rgb(0x29b6d8),
    lane_base: rgb(0x29b6d8),
    avatar_ring: rgb(0x262930),
    chip_fill: rgba(0x1a2a_36eb),
    chip_border: rgba(0x28b6_d2a6),
    ..DARK
};

/// JetBrains' dark UI, with Darcula's orange and yellow.
pub const DARCULA: Palette = Palette {
    background: rgb(0x1e1f22),
    chrome: rgb(0x2b2d30),
    side_panel: rgb(0x2b2d30),
    surface: rgb(0x2b2d30),
    field: rgb(0x1e1f22),
    text: rgb(0xbcbec4),
    text_strong: rgb(0xdfe1e5),
    border: rgba(0x4e51_57cc),
    separator: rgba(0x393b_40ff),
    primary: rgb(0xffc66d),
    primary_hover: rgb(0xe6ad55),
    primary_text: rgb(0x180e00),
    row_hover: rgba(0xffff_ff0d),
    row_selected: rgba(0x2e43_6eff),
    identity_card: rgba(0x393b_40cc),
    identity_text: rgb(0x9da0a8),
    success: rgb(0x6aab73),
    danger: rgb(0xf75464),
    scrollbar_thumb: rgb(0x4e5157),
    scrollbar_thumb_hover: rgb(0xffc66d),
    lane_base: rgb(0xcc7832),
    avatar_ring: rgb(0x393b40),
    chip_fill: rgba(0x3e30_1ceb),
    chip_border: rgba(0xcc78_32a6),
    ..DARK
};

/// Gruvbox dark, amber.
pub const EMBER: Palette = Palette {
    background: rgb(0x282828),
    chrome: rgb(0x1d2021),
    side_panel: rgb(0x1d2021),
    surface: rgb(0x3c3836),
    field: rgb(0x1d2021),
    text: rgb(0xebdbb2),
    text_muted: rgb(0xa89984),
    text_strong: rgb(0xfbf1c7),
    border: rgba(0x6659_4fb3),
    separator: rgba(0xfabd_2f1a),
    primary: rgb(0xfabd2f),
    primary_hover: rgb(0xd79921),
    primary_text: rgb(0x282828),
    row_hover: rgba(0xfabd_2f14),
    row_selected: rgba(0xfabd_2f2e),
    identity_card: rgba(0x504a_45b3),
    identity_text: rgb(0xbdae93),
    success: rgb(0xb8bb26),
    warning: rgb(0xfe8019),
    danger: rgb(0xfb4934),
    scrollbar_thumb: rgb(0x665c54),
    scrollbar_thumb_hover: rgb(0xfabd2f),
    lane_base: rgb(0xd79921),
    avatar_ring: rgb(0x3c3836),
    node_shadow: node_shadow(10, rgba(0x0000_00bf)),
    chip_fill: rgba(0x3c38_36e6),
    chip_border: rgba(0xd799_216b),
    ..DARK
};

/// The palette egui's dark style uses for `theme`: its own for a dark variant, else the plain dark one.
pub fn dark_palette(theme: SettingsTheme) -> &'static Palette {
    match theme {
        SettingsTheme::Forest => &FOREST,
        SettingsTheme::Submarine => &SUBMARINE,
        SettingsTheme::Darcula => &DARCULA,
        SettingsTheme::Ember => &EMBER,
        SettingsTheme::Dark | SettingsTheme::Light | SettingsTheme::System => &DARK,
    }
}

fn dark_palette_id() -> egui::Id {
    egui::Id::NULL.with("dark_palette")
}

pub const BODY_SIZE: f32 = 14.0;

/// The palette of the theme `ui` is drawn with.
pub fn palette(ui: &egui::Ui) -> &'static Palette {
    if !ui.visuals().dark_mode {
        return &LIGHT;
    }
    let theme = ui.data(|data| data.get_temp::<SettingsTheme>(dark_palette_id()));
    dark_palette(theme.unwrap_or(SettingsTheme::Dark))
}

/// Installs the light style and `theme`'s dark one, then picks between them; does nothing once installed.
pub fn apply(ctx: &egui::Context, theme: SettingsTheme) {
    let dark_theme = match theme {
        SettingsTheme::Light | SettingsTheme::System => SettingsTheme::Dark,
        dark_variant => dark_variant,
    };
    let installed = ctx.data(|data| data.get_temp::<SettingsTheme>(dark_palette_id()));
    if installed != Some(dark_theme) {
        ctx.data_mut(|data| data.insert_temp(dark_palette_id(), dark_theme));
        ctx.set_style_of(Theme::Light, style(&LIGHT, false));
        ctx.set_style_of(Theme::Dark, style(dark_palette(dark_theme), true));
    }
    ctx.set_theme(preference(theme));
}

/// The egui theme a setting picks: the dark variants are dark.
pub fn preference(theme: SettingsTheme) -> egui::ThemePreference {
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

/// The whole style for one palette.
/// A dialog: the window frame, padded as 2.x's dialogs, instead of the modal's default menu frame.
pub fn modal(ctx: &egui::Context, id: egui::Id) -> egui::Modal {
    egui::Modal::new(id).frame(egui::Frame::window(&ctx.global_style()))
}

/// A popover: the popup frame, padded as 2.x's popovers.
pub fn popover_frame(style: &egui::Style) -> egui::Frame {
    egui::Frame::popup(style).inner_margin(Margin::same(12))
}

pub fn style(palette: &Palette, dark: bool) -> egui::Style {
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
        window_margin: Margin::same(20),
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

#[cfg(test)]
mod tests;
