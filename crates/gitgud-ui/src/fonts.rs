//! The app's fonts: Nunito for text and Font Awesome 4.7 for icons, as in the 2.x app.
//! Both are under the SIL Open Font License 1.1, see `assets/fonts/LICENSE-*`.

use egui::epaint::text::VariationCoords;
use egui::{FontData, FontDefinitions, FontFamily, FontTweak};
use std::sync::Arc;

/// Family names for `FontFamily::Name`: Nunito at weights 600 and 700.
pub const SEMIBOLD: &str = "semibold";
pub const BOLD: &str = "bold";

pub const FOLDER: &str = "\u{f07b}";
pub const FOLDER_OPEN: &str = "\u{f07c}";
pub const BRANCH: &str = "\u{f126}";
pub const TAG: &str = "\u{f02b}";
pub const STASH: &str = "\u{f187}";
pub const COMMIT: &str = "\u{f192}";
pub const REFRESH: &str = "\u{f021}";
pub const SETTINGS: &str = "\u{f013}";
pub const CLOSE: &str = "\u{f00d}";
pub const MINIMIZE: &str = "\u{f2d1}";
pub const MAXIMIZE: &str = "\u{f2d0}";
pub const RESTORE: &str = "\u{f2d2}";

const NUNITO: &[u8] = include_bytes!("../assets/fonts/Nunito[wght].ttf");
const FONT_AWESOME: &[u8] = include_bytes!("../assets/fonts/FontAwesome.ttf");

/// Nunito as the proportional family (and the named weights), Font Awesome as their first fallback.
pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let default_fallbacks = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    fonts.font_data.insert(
        "FontAwesome".to_owned(),
        Arc::new(FontData::from_static(FONT_AWESOME)),
    );

    for (family, font_name, weight) in [
        (FontFamily::Proportional, "Nunito", 400.0),
        (FontFamily::Name(SEMIBOLD.into()), "Nunito-SemiBold", 600.0),
        (FontFamily::Name(BOLD.into()), "Nunito-Bold", 700.0),
    ] {
        // One variable font file, an instance per weight.
        let tweak = FontTweak {
            coords: VariationCoords::new([(b"wght", weight)]),
            ..Default::default()
        };
        fonts.font_data.insert(
            font_name.to_owned(),
            Arc::new(FontData::from_static(NUNITO).tweak(tweak)),
        );
        let mut font_names = vec![font_name.to_owned(), "FontAwesome".to_owned()];
        font_names.extend(default_fallbacks.iter().cloned());
        fonts.families.insert(family, font_names);
    }
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .push("FontAwesome".to_owned());

    ctx.set_fonts(fonts);
}
