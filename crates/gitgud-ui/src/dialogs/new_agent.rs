//! Starts an LLM CLI in a new linked worktree, on a task.

use crate::app::ViewContext;

#[derive(Default)]
pub struct NewAgent {}

impl NewAgent {
    pub fn show(&mut self, _ui: &mut egui::Ui, _view: &mut ViewContext) -> bool {
        false
    }
}
