use super::*;

#[test]
fn every_theme_but_system_has_its_own_preview() {
    assert_eq!(preview_colors(Theme::System), None);
    let previews: Vec<_> = THEMES
        .iter()
        .filter_map(|(theme, _)| preview_colors(*theme))
        .collect();
    assert_eq!(previews.len(), THEMES.len() - 1);
    assert!(
        previews
            .iter()
            .all(|colors| colors.accent != colors.background)
    );
}
