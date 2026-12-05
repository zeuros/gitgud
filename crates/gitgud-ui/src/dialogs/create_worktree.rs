//! Creates a linked worktree, on an existing branch or a new one.

use std::path::PathBuf;

use gitgud_core::repos::Refresh;
use gitgud_git::branch::parse_remote;

use super::form::{Footer, Task, error_label, footer};
use super::prompt::ref_name_error;
use crate::app::ViewContext;
use crate::fonts;

#[derive(Default)]
pub struct CreateWorktree {
    /// A branch or commit the new branch starts from.
    pub start_point: Option<String>,
    branch_name: String,
    worktree_path: String,
    is_initialized: bool,
    picking_folder: Option<Task<Option<PathBuf>>>,
}

impl CreateWorktree {
    pub fn new(start_point: Option<String>) -> Self {
        Self {
            start_point,
            ..Self::default()
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, view: &mut ViewContext) -> bool {
        let repos = view.repos;
        let Some(repo) = repos.current() else {
            return true;
        };
        let main_worktree_path = repo.id.to_string_lossy().into_owned();
        let branches = &repo.data().branches;
        if !self.is_initialized {
            self.is_initialized = true;
            if let Some(start_point) = self.start_point.clone() {
                self.select_start_point(&main_worktree_path, &start_point, branches);
            }
        }
        if let Some(picked) = self.picking_folder.as_ref().and_then(Task::result) {
            self.picking_folder = None;
            if let Some(folder) = picked {
                self.worktree_path = folder.to_string_lossy().into_owned();
            }
        }

        ui.label("Reference to check out");
        let mut picked_start_point = None;
        egui::ComboBox::from_id_salt("worktree_start_point")
            .width(ui.available_width())
            .selected_text(
                self.start_point
                    .as_deref()
                    .unwrap_or("Select a branch or commit"),
            )
            .height(320.0)
            .show_ui(ui, |ui| {
                for branch in branches {
                    let is_selected = self.start_point.as_deref() == Some(branch.name.as_str());
                    if ui
                        .selectable_label(
                            is_selected,
                            format!("{}  {}", fonts::BRANCH, branch.name),
                        )
                        .clicked()
                    {
                        picked_start_point = Some(branch.name.clone());
                    }
                }
            });
        if let Some(start_point) = picked_start_point {
            self.select_start_point(&main_worktree_path, &start_point, branches);
        }

        ui.label("Worktree branch to create");
        let branch_edit = ui.add(
            egui::TextEdit::singleline(&mut self.branch_name)
                .hint_text("new-branch-name")
                .desired_width(f32::INFINITY),
        );
        if branch_edit.changed() && !self.branch_name.trim().is_empty() {
            self.worktree_path =
                default_worktree_path(&main_worktree_path, self.branch_name.trim());
        }

        ui.label("Working directory");
        ui.horizontal(|ui| {
            let browse = ui.add_enabled(
                self.picking_folder.is_none(),
                egui::Button::new(format!("{}  Browse", fonts::FOLDER_OPEN)),
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.worktree_path)
                    .hint_text("/path/to/worktree")
                    .desired_width(ui.available_width() - browse.rect.width()),
            );
            if browse.clicked() {
                self.picking_folder = Some(Task::spawn(ui.ctx(), || {
                    rfd::FileDialog::new()
                        .set_title("Working directory")
                        .pick_folder()
                }));
            }
        });

        let branch_name = self.branch_name.trim();
        let worktree_path = self.worktree_path.trim();
        let branch_error = (!branch_name.is_empty())
            .then(|| ref_name_error(branch_name))
            .flatten();
        if let Some(error) = branch_error {
            error_label(ui, error);
        }
        let can_submit = self.start_point.is_some()
            && !branch_name.is_empty()
            && branch_error.is_none()
            && !worktree_path.is_empty();

        match footer(ui, "Create worktree", can_submit) {
            Footer::Cancel => true,
            Footer::None => false,
            Footer::Submit => {
                let Some(start_point) = &self.start_point else {
                    return false;
                };
                let branch_exists = branches
                    .iter()
                    .any(|branch| branch.is_local() && branch.name == branch_name);
                let args =
                    worktree_add_args(worktree_path, branch_name, start_point, branch_exists);
                let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
                view.git(&arg_refs, Refresh::LogsAndBranches);
                true
            }
        }
    }

    /// Selects the reference, naming the branch after it and the path after the branch.
    fn select_start_point(
        &mut self,
        main_worktree_path: &str,
        start_point: &str,
        branches: &[gitgud_git::branch::Branch],
    ) {
        self.start_point = Some(start_point.to_string());
        let Some(branch) = branches.iter().find(|branch| branch.name == start_point) else {
            return;
        };
        self.branch_name = if branch.is_remote() {
            parse_remote(&branch.name).branch
        } else {
            branch.name.clone()
        };
        self.worktree_path = default_worktree_path(main_worktree_path, &self.branch_name);
    }
}

/// A new worktree's folder, beside the main worktree.
fn default_worktree_path(main_worktree_path: &str, branch_name: &str) -> String {
    format!("{main_worktree_path}.worktrees/{branch_name}")
}

/// Checks out a local branch as it is, else creates it at `start_point` (`-b` refuses an existing branch).
fn worktree_add_args(
    worktree_path: &str,
    branch_name: &str,
    start_point: &str,
    branch_exists: bool,
) -> Vec<String> {
    let args: &[&str] = if branch_exists {
        &["worktree", "add", worktree_path, branch_name]
    } else {
        &[
            "worktree",
            "add",
            "-b",
            branch_name,
            worktree_path,
            start_point,
        ]
    };
    args.iter().map(|arg| arg.to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_worktree_goes_beside_the_main_worktree() {
        assert_eq!(
            default_worktree_path("/home/me/app", "feature/login"),
            "/home/me/app.worktrees/feature/login"
        );
    }

    #[test]
    fn an_existing_branch_is_checked_out_a_new_one_created() {
        assert_eq!(
            worktree_add_args("/w", "main", "origin/main", true),
            ["worktree", "add", "/w", "main"]
        );
        assert_eq!(
            worktree_add_args("/w", "login", "origin/login", false),
            ["worktree", "add", "-b", "login", "/w", "origin/login"]
        );
    }
}
