//! What the rustext editors share: their theme, keymap and view options, and syntax colors.

use std::sync::LazyLock;

use rustext_core::Text;
use rustext_egui::code_editor::WordWrap;
use rustext_egui::{EditorTheme, Keymap, ViewConfig};
use rustext_syntax::{LanguageRegistry, SyntaxHighlighter, SyntaxTheme};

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
                minimap: false,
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
        // Set each frame: the dark variants share dark mode.
        let palette = crate::theme::palette(ui);
        self.theme.scrollbar_thumb = palette.scrollbar_thumb;
        self.theme.scrollbar_thumb_hovered = palette.scrollbar_thumb_hover;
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
}
