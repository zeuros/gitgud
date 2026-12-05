//! Checking out a local branch that diverged from its upstream: reset it or merge.

use std::sync::Arc;

use gitgud_core::history::{CommandHistory, git_action};
use gitgud_git::{Git, Result};

use super::git_job::{GitJob, filled_button};
use crate::app::ViewContext;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reconcile {
    /// Merges the remote branch into the local one.
    Merge,
    /// Resets the local branch to the remote one, losing its own commits.
    Reset,
}

pub struct DivergedBranch {
    pub local_branch: String,
    pub remote_branch: String,
    job: Option<GitJob>,
}

impl DivergedBranch {
    pub fn new(local_branch: &str, remote_branch: &str) -> Self {
        Self {
            local_branch: local_branch.into(),
            remote_branch: remote_branch.into(),
            job: None,
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, view: &mut ViewContext) -> bool {
        if let Some(job) = &mut self.job {
            return job.show(ui, view).is_some();
        }

        ui.horizontal_wrapped(|ui| {
            ui.label("Local");
            ui.strong(format!("'{}'", self.local_branch));
            ui.label("has diverged from");
            ui.strong(format!("'{}'.", self.remote_branch));
            ui.label("Choose how to reconcile.");
        });
        ui.add_space(8.0);
        let mut chosen = None;
        let mut cancelled = false;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let palette = crate::theme::palette(ui);
            if ui
                .add(filled_button(ui, "Reset local to remote", palette.danger))
                .on_hover_text(
                    "Resets local to remote: cleaner linear history, but local commits are permanently lost.",
                )
                .clicked()
            {
                chosen = Some(Reconcile::Reset);
            }
            if ui
                .add(filled_button(ui, "Merge remote into local", palette.success))
                .on_hover_text(
                    "Merges remote into local: preserves all commits but adds a merge commit.",
                )
                .clicked()
            {
                chosen = Some(Reconcile::Merge);
            }
            cancelled = ui.button("Cancel").clicked();
        });
        if cancelled {
            return true;
        }
        if let Some(reconcile) = chosen {
            self.start(ui.ctx(), view, reconcile);
        }
        false
    }

    fn start(&mut self, ctx: &egui::Context, view: &mut ViewContext, reconcile: Reconcile) {
        let Some(repo) = view.repos.current() else {
            return;
        };
        let git = repo.git();
        let history = Arc::clone(view.history);
        let (local, remote) = (self.local_branch.clone(), self.remote_branch.clone());
        let success_message = match reconcile {
            Reconcile::Merge => format!("Merged {remote} into {local}"),
            Reconcile::Reset => format!("Reset {local} to {remote}"),
        };
        self.job = Some(GitJob::start(
            ctx,
            format!("Checking out {local}…"),
            success_message,
            format!("Couldn't reconcile {local} with {remote}"),
            move || checkout_and_reconcile(&git, &history, &local, &remote, reconcile),
        ));
    }
}

/// Checks out `local` and merges or resets it to `remote`, local changes stashed meanwhile.
fn checkout_and_reconcile(
    git: &Git,
    history: &CommandHistory,
    local: &str,
    remote: &str,
    reconcile: Reconcile,
) -> Result<()> {
    let has_changes = !git.run(&["status", "--porcelain"])?.trim().is_empty();
    for args in reconcile_steps(local, remote, reconcile, has_changes) {
        git_action(git, history, &args)?;
    }
    Ok(())
}

/// The git commands of [`checkout_and_reconcile`]. A reset leaves the changes in the stash: they were made on
/// the commits it drops.
fn reconcile_steps<'a>(
    local: &'a str,
    remote: &'a str,
    reconcile: Reconcile,
    has_changes: bool,
) -> Vec<Vec<&'a str>> {
    let mut steps = Vec::new();
    if has_changes {
        steps.push(vec!["stash", "push", "-u"]);
    }
    steps.push(vec!["checkout", local]);
    match reconcile {
        Reconcile::Merge => {
            steps.push(vec!["merge", remote]);
            if has_changes {
                steps.push(vec!["stash", "pop"]);
            }
        }
        Reconcile::Reset => steps.push(vec!["reset", "--hard", remote]),
    }
    steps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_between_stashing_and_popping_the_changes() {
        assert_eq!(
            reconcile_steps("feature", "origin/feature", Reconcile::Merge, true),
            [
                vec!["stash", "push", "-u"],
                vec!["checkout", "feature"],
                vec!["merge", "origin/feature"],
                vec!["stash", "pop"],
            ]
        );
    }

    #[test]
    fn resets_leaving_the_changes_stashed() {
        assert_eq!(
            reconcile_steps("feature", "origin/feature", Reconcile::Reset, true),
            [
                vec!["stash", "push", "-u"],
                vec!["checkout", "feature"],
                vec!["reset", "--hard", "origin/feature"],
            ]
        );
        assert_eq!(
            reconcile_steps("feature", "origin/feature", Reconcile::Reset, false).len(),
            2
        );
    }
}
