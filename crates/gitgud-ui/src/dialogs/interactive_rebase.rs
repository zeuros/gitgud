//! Reorders, drops, squashes and rewords the commits above `onto`, then rebases.

use crate::app::ViewContext;

pub struct InteractiveRebase {
    pub onto: String,
}

impl InteractiveRebase {
    pub fn new(onto: &str) -> Self {
        Self { onto: onto.into() }
    }

    pub fn title(&self) -> String {
        format!("Interactive rebase onto {}", self.onto)
    }

    pub fn show(&mut self, _ui: &mut egui::Ui, _view: &mut ViewContext) -> bool {
        false
    }
}
