//! Squashes a chain of commits into one, editing its message.

use crate::app::ViewContext;
use gitgud_git::commit::Commit;
pub struct Squash {
    pub chain: Vec<Commit>,
}

impl Squash {
    pub fn new(chain: Vec<Commit>) -> Self {
        Self { chain }
    }

    pub fn title(&self) -> String {
        format!("Squash {} commits", self.chain.len())
    }

    pub fn show(&mut self, _ui: &mut egui::Ui, _view: &mut ViewContext) -> bool {
        false
    }
}
