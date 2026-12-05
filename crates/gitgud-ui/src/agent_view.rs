//! An agent's terminal and transcript, in place of the log.

use crate::app::ViewContext;

#[derive(Default)]
pub struct AgentView {}

impl AgentView {
    pub fn is_open(&self) -> bool {
        false
    }
}

pub fn show(_ui: &mut egui::Ui, _state: &mut AgentView, _view: &mut ViewContext) {}
