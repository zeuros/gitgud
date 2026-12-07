//! A push rejected because the remote branch moved: pull, merge, rebase or force push.

use std::sync::Arc;

use gitgud_core::ahead_behind::ahead_behind;
use gitgud_core::history::git_action;
use gitgud_core::repos::Refresh;
use gitgud_git::worktree::worktree_name;

use super::git_job::{GitJob, filled_button};
use crate::app::ViewContext;
use crate::loader::Loader;

pub struct BehindRemote {
    pub local_ref: String,
    pub remote_ref: String,
    pub is_diverged: bool,
    /// The worktree that has the local branch checked out, when it's not the current one.
    pub other_worktree_path: Option<String>,
    remote: String,
    remote_branch: String,
    /// The rejected push set the upstream: so does reconciling.
    sets_upstream: bool,
    /// Fetches the remote branch, then tells whether the local one diverged from it.
    comparison: Loader<bool>,
    job: Option<GitJob>,
}

/// What the user chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Choice {
    Pull,
    Merge,
    Rebase,
    ForcePush,
}

impl Choice {
    /// What the choice does to `local` and `remote`, shown under the buttons.
    fn hint(self, local: &str, remote: &str) -> String {
        match self {
            Choice::Pull => format!(
                "Fast-forwards {local} to {remote}: it gains {remote}'s commits, no merge commit."
            ),
            Choice::Merge => {
                format!("Merges {remote} into {local}: keeps every commit, adds a merge commit.")
            }
            Choice::Rebase => format!(
                "Replays {local}'s commits on {remote}: a linear history, the commits get new hashes."
            ),
            Choice::ForcePush => {
                format!("Replaces {remote} with {local}: the commits only {remote} has are lost.")
            }
        }
    }
}

impl BehindRemote {
    pub fn new(
        local_ref: &str,
        remote_ref: &str,
        is_diverged: bool,
        other_worktree_path: Option<String>,
    ) -> Self {
        let (remote, remote_branch) = remote_ref.split_once('/').unwrap_or((remote_ref, ""));
        Self {
            local_ref: local_ref.into(),
            remote_ref: remote_ref.into(),
            is_diverged,
            other_worktree_path,
            remote: remote.into(),
            remote_branch: remote_branch.into(),
            sets_upstream: false,
            comparison: Loader::default(),
            job: None,
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, view: &mut ViewContext) -> bool {
        if let Some(job) = &mut self.job {
            return job.show(ui, view).is_some();
        }
        if !self.compare(ui, view) {
            return false;
        }

        let palette = crate::theme::palette(ui);
        let (local, remote) = (&self.local_ref, &self.remote_ref);
        ui.horizontal_wrapped(|ui| {
            ui.strong(format!("'{local}'"));
            if self.is_diverged {
                ui.label("has diverged from");
                ui.strong(format!("'{remote}'."));
                ui.label("Choose how to reconcile before pushing.");
            } else {
                ui.label("is behind");
                ui.strong(format!("'{remote}'."));
                ui.label("Update your branch by doing a pull.");
            }
        });
        if let Some(path) = &self.other_worktree_path {
            let to_do = if self.is_diverged {
                "rebase or merge"
            } else {
                "pull"
            };
            ui.horizontal_wrapped(|ui| {
                ui.label("It's checked out in worktree");
                ui.strong(worktree_name(path));
                ui.label(format!(": switch to it to {to_do}."));
            });
        }

        ui.add_space(8.0);
        let can_update = self.other_worktree_path.is_none();
        let mut choice = None;
        let mut hovered = None;
        let mut cancelled = false;
        let mut button =
            |ui: &mut egui::Ui, button: egui::Button, enabled: bool, option: Choice| {
                let response = ui.add_enabled(enabled, button);
                if response.hovered() {
                    hovered = Some(option);
                }
                if response.clicked() {
                    choice = Some(option);
                }
            };
        // Fixed height: a right-to-left row takes all the height left, growing the window.
        let row_size = egui::vec2(ui.available_width(), ui.spacing().interact_size.y);
        let row_layout = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(row_size, row_layout, |ui| {
            if self.is_diverged {
                let merge = filled_button(ui, "Merge", palette.success);
                button(ui, merge, can_update, Choice::Merge);
                button(ui, egui::Button::new("Rebase"), can_update, Choice::Rebase);
            } else {
                let pull = filled_button(ui, "Pull (fast-forward if possible)", palette.success);
                button(ui, pull, can_update, Choice::Pull);
            }
            let force_push = filled_button(ui, "Force push", palette.danger);
            button(ui, force_push, true, Choice::ForcePush);
            cancelled = ui.button("Cancel").clicked();
        });
        // What the hovered button does, else the recommended one.
        let recommended = if self.is_diverged {
            Choice::Merge
        } else {
            Choice::Pull
        };
        let hint = hovered.unwrap_or(recommended).hint(local, remote);
        ui.add_space(6.0);
        ui.label(egui::RichText::new(hint).small().weak());
        if cancelled {
            return true;
        }
        match choice {
            Some(choice) => self.reconcile(ui.ctx(), view, choice),
            None => false,
        }
    }

    /// Compares the branches once the dialog opens; true once done.
    fn compare(&mut self, ui: &mut egui::Ui, view: &mut ViewContext) -> bool {
        let Some(repo) = view.repos.current() else {
            return true;
        };
        if !self.comparison.is_for("comparison") {
            self.other_worktree_path = repo.other_worktree_of(&self.local_ref);
            let git = repo.git();
            let history = Arc::clone(view.history);
            let (local, remote, remote_branch, remote_ref) = (
                self.local_ref.clone(),
                self.remote.clone(),
                self.remote_branch.clone(),
                self.remote_ref.clone(),
            );
            let sets_upstream = self.sets_upstream;
            self.comparison
                .load(ui.ctx(), "comparison".into(), move || {
                    // The push was rejected for commits the remote-tracking branch may not have yet.
                    let _ = git.run(&["fetch", &remote, &remote_branch]);
                    if sets_upstream {
                        let upstream = format!("--set-upstream-to={remote_ref}");
                        let _ = git_action(&git, &history, &["branch", &upstream, &local]);
                    }
                    Ok(ahead_behind(
                        &git,
                        &format!("refs/heads/{local}"),
                        &format!("refs/remotes/{remote_ref}"),
                    )
                    .is_ok_and(|counts| counts.is_diverged()))
                });
        }
        match self.comparison.result() {
            Some(Ok(is_diverged)) => {
                self.is_diverged = *is_diverged;
                true
            }
            Some(Err(_)) => true,
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!("Comparing with {}…", self.remote_ref));
                });
                false
            }
        }
    }

    /// Carries out `choice`; true when the dialog is done.
    fn reconcile(&mut self, ctx: &egui::Context, view: &mut ViewContext, choice: Choice) -> bool {
        let Some(repo) = view.repos.current() else {
            return true;
        };
        let (local, remote, remote_ref) = (&self.local_ref, &self.remote, &self.remote_ref);
        let refspec = format!("{local}:{}", self.remote_branch);
        let is_head = repo
            .head_branch()
            .is_some_and(|branch| &branch.name == local);
        match choice {
            Choice::ForcePush => {
                let mut args = vec!["push", "--force-with-lease"];
                if self.sets_upstream {
                    args.push("--set-upstream");
                }
                args.extend([remote.as_str(), &refspec]);
                view.git(&args, Refresh::LogsAndBranches);
            }
            // git refuses to fetch into the checked out branch: it's pulled instead.
            Choice::Pull if is_head => view.git(
                &["pull", "--ff-only", remote, &self.remote_branch],
                Refresh::All,
            ),
            Choice::Pull => view.git(
                &["fetch", remote, &format!("{}:{local}", self.remote_branch)],
                Refresh::LogsAndBranches,
            ),
            Choice::Rebase => view.git(&["rebase", "--autostash", remote_ref, local], Refresh::All),
            Choice::Merge => {
                let git = repo.git();
                let history = Arc::clone(view.history);
                let (local, remote_ref) = (local.clone(), remote_ref.clone());
                self.job = Some(GitJob::start(
                    ctx,
                    format!("Merging {remote_ref} into {local}…"),
                    format!("Merged {remote_ref} into {local}"),
                    "Merge failed",
                    move || {
                        if !is_head {
                            git_action(&git, &history, &["checkout", &local])?;
                        }
                        git_action(&git, &history, &["merge", "--no-ff", &remote_ref])?;
                        Ok(())
                    },
                ));
                return false;
            }
        }
        true
    }
}

/// The dialog a failed push opens, when git rejected it because the remote branch is ahead.
pub fn on_git_failed(args: &[String], error: &str) -> Option<BehindRemote> {
    if !is_rejected_as_behind(error) {
        return None;
    }
    let push = parse_push(args)?;
    let mut dialog = BehindRemote::new(
        &push.local_branch,
        &format!("{}/{}", push.remote, push.remote_branch),
        false,
        None,
    );
    dialog.sets_upstream = push.sets_upstream;
    Some(dialog)
}

/// git's rejection of a push that isn't a fast-forward of the remote branch.
fn is_rejected_as_behind(error: &str) -> bool {
    error.contains("[rejected]")
        && (error.contains("(fetch first)") || error.contains("(non-fast-forward)"))
}

#[derive(Debug, PartialEq)]
struct Push {
    remote: String,
    local_branch: String,
    remote_branch: String,
    sets_upstream: bool,
}

/// Reads `git push [options] <remote> <local>[:<remote branch>]`.
fn parse_push(args: &[String]) -> Option<Push> {
    let (command, rest) = args.split_first()?;
    if command != "push" {
        return None;
    }
    let (options, positionals): (Vec<&String>, Vec<&String>) =
        rest.iter().partition(|arg| arg.starts_with('-'));
    let [remote, refspec] = positionals.as_slice() else {
        return None;
    };
    let refspec = refspec.trim_start_matches('+');
    let (source, destination) = refspec.split_once(':').unwrap_or((refspec, refspec));
    let branch_name = |name: &str| name.trim_start_matches("refs/heads/").to_string();
    Some(Push {
        remote: remote.to_string(),
        local_branch: branch_name(source),
        remote_branch: branch_name(destination),
        sets_upstream: options
            .iter()
            .any(|option| *option == "--set-upstream" || *option == "-u"),
    })
}

#[cfg(test)]
mod tests;
