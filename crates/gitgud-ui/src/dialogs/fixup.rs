//! Adds the staged changes to a past commit: commits them as its fixup, then squashes them into it.

use gitgud_core::rebase_plan;
use gitgud_git::commit::{Commit, short};

use super::git_job::{GitJob, filled_button};
use crate::app::ViewContext;

pub struct Fixup {
    commit: Commit,
    job: Option<GitJob>,
}

impl Fixup {
    pub fn new(commit: Commit) -> Self {
        Self { commit, job: None }
    }

    pub fn title(&self) -> String {
        format!("Fixup {}", short(&self.commit.sha))
    }

    pub fn show(&mut self, ui: &mut egui::Ui, view: &mut ViewContext) -> bool {
        if let Some(job) = &mut self.job {
            return job.show(ui, view).is_some();
        }
        ui.label(format!(
            "Adds the staged changes to \u{201c}{}\u{201d}, rewriting it and the commits after it.",
            self.commit.summary
        ));
        let mut confirmed =
            ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
        let mut cancelled = false;
        ui.add_space(8.0);
        super::form::button_row(ui, |ui| {
            let palette = crate::theme::palette(ui);
            confirmed |= ui
                .add(filled_button(ui, "Fixup", palette.primary))
                .clicked();
            cancelled = ui.button("Cancel").clicked();
        });
        if confirmed {
            self.start(ui.ctx(), view);
        }
        cancelled
    }

    fn start(&mut self, ctx: &egui::Context, view: &ViewContext) {
        let Some(repo) = view.repos.current() else {
            return;
        };
        let git = repo.git();
        let history = view.history.clone();
        let sha = self.commit.sha.clone();
        self.job = Some(GitJob::start(
            ctx,
            "Squashing the fixup…",
            "Fixup squashed",
            "Fixup failed",
            move || {
                let sequence_editor = rebase_plan::sequence_editor()?;
                rebase_plan::fixup(&git, &history, &sequence_editor, &sha)
            },
        ));
    }
}
