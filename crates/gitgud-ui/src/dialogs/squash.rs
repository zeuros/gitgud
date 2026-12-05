//! Squashes a chain of commits into one, editing its message.

use gitgud_core::rebase_plan;
use gitgud_core::repos::Action;
use gitgud_git::commit::Commit;

use super::git_job::{GitJob, filled_button};
use crate::app::ViewContext;

pub struct Squash {
    /// Newest first, as `rebase::squashable_chain` gives it.
    pub chain: Vec<Commit>,
    summary: String,
    description: String,
    job: Option<GitJob>,
}

impl Squash {
    pub fn new(chain: Vec<Commit>) -> Self {
        let (summary, description) = prefilled_message(&chain);
        Self {
            chain,
            summary,
            description,
            job: None,
        }
    }

    pub fn title(&self) -> String {
        format!("Squash {} commits", self.chain.len())
    }

    pub fn show(&mut self, ui: &mut egui::Ui, view: &mut ViewContext) -> bool {
        if let Some(job) = &mut self.job {
            return match job.show(ui, view) {
                Some(true) => {
                    view.act(Action::SelectCommits(Vec::new()));
                    true
                }
                Some(false) => true,
                None => false,
            };
        }

        let summary_response = ui.add(
            egui::TextEdit::singleline(&mut self.summary)
                .hint_text("Summary")
                .desired_width(f32::INFINITY),
        );
        if ui.memory(|memory| memory.focused().is_none()) {
            summary_response.request_focus();
        }
        ui.add(
            egui::TextEdit::multiline(&mut self.description)
                .hint_text("Description")
                .desired_rows(8)
                .desired_width(f32::INFINITY),
        );

        let can_squash = !self.summary.trim().is_empty();
        let mut confirmed = can_squash
            && ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
        let mut cancelled = false;
        ui.add_space(8.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let palette = crate::theme::palette(ui);
            confirmed |= ui
                .add_enabled(can_squash, filled_button(ui, "Squash", palette.primary))
                .clicked();
            cancelled = ui.button("Cancel").clicked();
        });
        if cancelled {
            return true;
        }
        if confirmed {
            self.start(ui.ctx(), view);
        }
        false
    }

    fn start(&mut self, ctx: &egui::Context, view: &mut ViewContext) {
        let Some(repo) = view.repos.current() else {
            return;
        };
        let git = repo.git();
        let message = squash_message(&self.summary, &self.description);
        let chain_shas: Vec<String> = self.chain.iter().map(|commit| commit.sha.clone()).collect();
        let count = chain_shas.len();
        self.job = Some(GitJob::start(
            ctx,
            format!("Squashing {count} commits…"),
            format!("Squashed {count} commits"),
            "Squash failed",
            move || {
                let sequence_editor = rebase_plan::sequence_editor()?;
                rebase_plan::squash(&git, &sequence_editor, &chain_shas, &message)
            },
        ));
    }
}

fn full_message(commit: &Commit) -> String {
    format!("{}\n\n{}", commit.summary, commit.body)
        .trim()
        .to_string()
}

/// Like git's own squash message: the oldest commit's summary, then its body and the newer commits' messages.
fn prefilled_message(chain: &[Commit]) -> (String, String) {
    let Some((oldest, newer)) = chain.split_last() else {
        return (String::new(), String::new());
    };
    let description = std::iter::once(oldest.body.trim().to_string())
        .chain(newer.iter().rev().map(full_message))
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    (oldest.summary.clone(), description)
}

fn squash_message(summary: &str, description: &str) -> String {
    format!("{}\n\n{description}", summary.trim())
        .trim()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(summary: &str, body: &str) -> Commit {
        Commit {
            summary: summary.into(),
            body: body.into(),
            ..Default::default()
        }
    }

    #[test]
    fn prefills_the_oldest_summary_then_the_messages_oldest_first() {
        let chain = [
            commit("c", ""),
            commit("b", "b's body"),
            commit("a", "a's body\n"),
        ];

        let (summary, description) = prefilled_message(&chain);

        assert_eq!(summary, "a");
        assert_eq!(description, "a's body\n\nb\n\nb's body\n\nc");
    }

    #[test]
    fn skips_an_empty_oldest_body() {
        let (_, description) = prefilled_message(&[commit("b", ""), commit("a", "")]);
        assert_eq!(description, "b");
    }

    #[test]
    fn joins_summary_and_description() {
        assert_eq!(squash_message(" a ", "body\n"), "a\n\nbody");
        assert_eq!(squash_message("a", ""), "a");
    }
}
