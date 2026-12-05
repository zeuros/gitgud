//! Asks for one line of text, then runs git with it.

use crate::app::ViewContext;
use gitgud_core::repos::Refresh;
/// `args` holds `{}` where the text goes.
pub struct Prompt {
    pub title: String,
    pub text: String,
    pub args: Vec<String>,
    pub refresh: Refresh,
}

impl Prompt {
    pub fn new(title: &str, initial_text: &str, args: Vec<String>, refresh: Refresh) -> Self {
        Self {
            title: title.into(),
            text: initial_text.into(),
            args,
            refresh,
        }
    }

    pub fn title(&self) -> String {
        self.title.clone()
    }

    pub fn show(&mut self, _ui: &mut egui::Ui, _view: &mut ViewContext) -> bool {
        false
    }
}
