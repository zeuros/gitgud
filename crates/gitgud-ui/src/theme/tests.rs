use super::*;

#[test]
fn a_dark_variant_installs_its_palette_as_the_dark_style() {
    let ctx = egui::Context::default();
    apply(&ctx, SettingsTheme::Forest);
    let dark_style = ctx.style_of(Theme::Dark);
    assert_eq!(dark_style.visuals.panel_fill, FOREST.background);
    assert_eq!(
        ctx.options(|options| options.theme_preference),
        egui::ThemePreference::Dark
    );
}

#[test]
fn the_light_theme_keeps_the_plain_dark_style() {
    let ctx = egui::Context::default();
    apply(&ctx, SettingsTheme::Ember);
    apply(&ctx, SettingsTheme::Light);
    assert_eq!(
        ctx.style_of(Theme::Dark).visuals.panel_fill,
        DARK.background
    );
}
