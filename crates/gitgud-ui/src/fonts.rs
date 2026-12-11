//! The app's fonts: Nunito for text, Font Awesome 4.7 for icons, as in the 2.x app, and the system's color emoji.
//! Both are under the SIL Open Font License 1.1, see `assets/fonts/LICENSE-*`.

use egui::epaint::text::VariationCoords;
use egui::{FontData, FontDefinitions, FontFamily, FontTweak};
use fontique::{
    Collection, CollectionOptions, GenericFamily, QueryFamily, QueryStatus, SourceCache,
};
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
pub const FORWARD: &str = "\u{f04e}";
pub const COMPRESS: &str = "\u{f066}";
pub const CODE_FORK: &str = "\u{f126}";
pub const LIST_OL: &str = "\u{f0cb}";
pub const CLOUD_UPLOAD: &str = "\u{f0ee}";
pub const UNDO: &str = "\u{f0e2}";
pub const TREE: &str = "\u{f1bb}";
pub const SIGN_IN: &str = "\u{f090}";
pub const COPY: &str = "\u{f0c5}";
pub const PLUS: &str = "\u{f067}";
pub const MINUS: &str = "\u{f068}";
pub const TRASH: &str = "\u{f1f8}";
pub const PENCIL: &str = "\u{f040}";
pub const CLOUD_DOWNLOAD: &str = "\u{f0ed}";
pub const EXTERNAL_LINK: &str = "\u{f08e}";
pub const LINK: &str = "\u{f0c1}";
pub const DOWNLOAD: &str = "\u{f019}";
pub const LEVEL_DOWN: &str = "\u{f149}";
pub const HAND_GRAB: &str = "\u{f255}";
pub const ARROW_UP: &str = "\u{f062}";
pub const ARROW_DOWN: &str = "\u{f063}";
pub const CHEVRON_UP: &str = "\u{f077}";
pub const CHEVRON_DOWN: &str = "\u{f078}";
pub const USER: &str = "\u{f007}";
pub const HISTORY: &str = "\u{f1da}";
pub const CUT: &str = "\u{f0c4}";
pub const PASTE: &str = "\u{f0ea}";
pub const ERASER: &str = "\u{f12d}";
pub const EYE_SLASH: &str = "\u{f070}";

const NUNITO: &[u8] = include_bytes!("../assets/fonts/Nunito[wght].ttf");
const FONT_AWESOME: &[u8] = include_bytes!("../assets/fonts/FontAwesome.ttf");
/// egui's monochrome emoji font, which the system's color one goes before.
const MONOCHROME_EMOJI: &str = "NotoEmoji-Regular";
const SYSTEM_EMOJI: &str = "SystemEmoji";

/// Nunito as the proportional family (and the named weights), Font Awesome as their first fallback. The system's
/// emoji font is looked up on a thread (enumerating the system fonts takes a while), then added.
pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(definitions(None));
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        if let Some(emoji_font) = system_emoji_font() {
            ctx.set_fonts(definitions(Some(emoji_font)));
            ctx.request_repaint();
        }
    });
}

fn definitions(emoji_font: Option<FontData>) -> FontDefinitions {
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

    if let Some(emoji_font) = emoji_font {
        fonts
            .font_data
            .insert(SYSTEM_EMOJI.to_owned(), Arc::new(emoji_font));
        for font_names in fonts.families.values_mut() {
            let position = font_names
                .iter()
                .position(|name| name == MONOCHROME_EMOJI)
                .unwrap_or(font_names.len());
            font_names.insert(position, SYSTEM_EMOJI.to_owned());
        }
    }
    fonts
}

/// The system's emoji font (fontconfig's `emoji` family on Linux), color when there is one.
fn system_emoji_font() -> Option<FontData> {
    let mut collection = Collection::new(CollectionOptions {
        shared: false,
        system_fonts: true,
    });
    let mut source_cache = SourceCache::default();
    let mut query = collection.query(&mut source_cache);
    query.set_families([QueryFamily::Generic(GenericFamily::Emoji)]);
    let mut emoji_font = None;
    query.matches_with(|font| {
        let (blob, _blob_id) = font.blob.clone().into_raw_parts();
        emoji_font = Some(FontData::from_blob(blob, font.index));
        QueryStatus::Stop
    });
    emoji_font
}
