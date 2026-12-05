//! Creates a linked worktree, on an existing branch or a new one.

use crate::app::ViewContext;

#[derive(Default)]
pub struct CreateWorktree {
    /// A branch or commit the new branch starts from.
    pub start_point: Option<String>,
}

impl CreateWorktree {
    pub fn new(start_point: Option<String>) -> Self {
        Self { start_point }
    }

    pub fn show(&mut self, _ui: &mut egui::Ui, _view: &mut ViewContext) -> bool {
        false
    }
}
