//! The left panel's context menus: branches, remotes, tags, stashes, worktrees and agents.

use crate::app::ViewContext;
use crate::left_panel::tree::Node;

/// Opens the row's menu on a right click.
pub fn row_menu(_response: &egui::Response, _node: &Node, _view: &mut ViewContext) {}
