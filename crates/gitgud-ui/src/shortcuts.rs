//! Keyboard shortcuts that act on the whole window.

use crate::app::{ViewContext, Views};

#[derive(Default)]
pub struct Shortcuts {}

/// Runs the shortcuts pressed this frame, before the views are drawn.
pub fn handle(_ui: &mut egui::Ui, _views: &mut Views, _view: &mut ViewContext) {}
