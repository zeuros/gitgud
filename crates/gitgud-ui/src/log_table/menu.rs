//! A commit's context menu in the log.

use gitgud_core::repos::Repo;

use crate::app::ViewContext;

/// Opens the row's menu on a right click; `sha` is the row's commit, or the working tree's row.
pub fn commit_menu(_response: &egui::Response, _repo: &Repo, _sha: &str, _view: &mut ViewContext) {}
