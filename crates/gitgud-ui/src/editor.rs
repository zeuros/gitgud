//! What the rustext editors share: their theme, keymap and view options, syntax colors, and
//! the `.editorconfig` settings.

use std::path::Path;
use std::sync::LazyLock;

use rustext_core::Text;
use rustext_egui::code_editor::WordWrap;
use rustext_egui::{EditorTheme, Keymap, ViewConfig};
use rustext_syntax::{LanguageRegistry, SyntaxHighlighter, SyntaxTheme};
use rustext_workspace::EditorconfigSettings;

use crate::app::ViewContext;

/// Opacity of the editors' scrollbar and minimap sliders over the theme's thumb colours.
const SLIDER_OPACITY: f32 = 0.5;
const SLIDER_HOVERED_OPACITY: f32 = 0.7;

/// The bundled grammars, loaded once.
static LANGUAGES: LazyLock<LanguageRegistry> = LazyLock::new(LanguageRegistry::new);

/// The editors' look and keys, following egui's dark or light mode.
pub struct EditorStyle {
    pub theme: EditorTheme,
    pub keymap: Keymap,
    pub view_config: ViewConfig,
    is_dark: bool,
}

impl Default for EditorStyle {
    fn default() -> Self {
        Self {
            theme: EditorTheme::gitgud_dark(),
            keymap: Keymap::vscode(),
            view_config: ViewConfig {
                minimap: true,
                sticky_scroll: false,
                folding: false,
                lightbulb: false,
                word_wrap: WordWrap::Off,
                ..ViewConfig::default()
            },
            is_dark: true,
        }
    }
}

impl EditorStyle {
    /// Follows the UI's theme and monospace size; returns whether the theme changed.
    pub fn update(&mut self, ui: &egui::Ui) -> bool {
        self.view_config.font_size = ui.style().text_styles[&egui::TextStyle::Monospace].size;
        let is_dark = ui.visuals().dark_mode;
        let changed = is_dark != self.is_dark;
        if changed {
            self.is_dark = is_dark;
            self.theme = if is_dark {
                EditorTheme::gitgud_dark()
            } else {
                EditorTheme::gitgud_light()
            };
        }
        // Set each frame: the dark variants share dark mode. See-through, so the overview
        // ruler's change marks and the minimap show under the sliders.
        let palette = crate::theme::palette(ui);
        self.theme.scrollbar_thumb = palette.scrollbar_thumb.gamma_multiply(SLIDER_OPACITY);
        self.theme.scrollbar_thumb_hovered = palette
            .scrollbar_thumb_hover
            .gamma_multiply(SLIDER_HOVERED_OPACITY);
        changed
    }

    pub fn syntax_theme(&self) -> SyntaxTheme {
        if self.is_dark {
            SyntaxTheme::dark_modern()
        } else {
            SyntaxTheme::light_modern()
        }
    }

    /// Syntax colors for `path`, whose language comes from its name or its first line.
    pub fn highlighter(&self, path: &str, text: &Text) -> SyntaxHighlighter {
        let language = LANGUAGES.detect(path, &text.line_content(0));
        SyntaxHighlighter::new(&LANGUAGES, language, self.syntax_theme())
    }

    /// A ruler at the `.editorconfig`'s `max_line_length`, if any.
    pub fn follow_editorconfig(&mut self, settings: &EditorconfigSettings) {
        self.view_config.rulers = settings.max_line_length.into_iter().collect();
    }
}

/// The current repository's working tree, where `.editorconfig` files are read.
pub fn working_tree_path<'a>(view: &ViewContext<'a>) -> Option<&'a Path> {
    view.repos.current().map(|repo| repo.cwd())
}

/// What `.editorconfig` sets for `path` in `working_tree_path`; nothing without one.
pub fn editorconfig_settings(working_tree_path: Option<&Path>, path: &str) -> EditorconfigSettings {
    working_tree_path.map_or_else(EditorconfigSettings::default, |working_tree_path| {
        rustext_workspace::editorconfig_settings(&working_tree_path.join(path))
    })
}
