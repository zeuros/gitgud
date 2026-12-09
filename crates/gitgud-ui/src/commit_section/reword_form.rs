//! The selected commit's "Amend commit message" form: rewords it through a rebase.

use egui::{Key, KeyboardShortcut, Modifiers};
use gitgud_core::rebase_plan;
use gitgud_git::commit::Commit;

use super::commit_form::CommitMessage;
use crate::app::ViewContext;
use crate::dialogs::git_job::{GitJob, filled_button};
use crate::theme;

const REWORD_SHORTCUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Enter);

/// The form of the commit `sha`; the refresh after a reword selects the rewritten commit.
#[derive(Default)]
pub struct RewordForm {
    sha: String,
    initial_message: CommitMessage,
    message: CommitMessage,
    job: Option<GitJob>,
}

impl RewordForm {
    /// Starts over from `commit`'s message once another commit is selected.
    fn follow(&mut self, commit: &Commit) {
        if self.job.is_none() && self.sha != commit.sha {
            self.sha = commit.sha.clone();
            self.initial_message = CommitMessage::new(&commit.summary, commit.body.trim());
            self.message = self.initial_message.clone();
        }
    }

    fn can_reword(&self) -> bool {
        self.job.is_none()
            && !self.message.summary.trim().is_empty()
            && self.message != self.initial_message
    }
}

/// `summary`, then the description as a second paragraph.
pub fn message_text(message: &CommitMessage) -> String {
    format!(
        "{}\n\n{}",
        message.summary.trim(),
        message.description.trim()
    )
    .trim()
    .to_string()
}

pub fn show(ui: &mut egui::Ui, form: &mut RewordForm, view: &mut ViewContext, commit: &Commit) {
    form.follow(commit);
    ui.vertical_centered(|ui| ui.label("Amend commit message"));
    let summary = ui.add(
        egui::TextEdit::singleline(&mut form.message.summary)
            .hint_text("Summary")
            .desired_width(f32::INFINITY),
    );
    name_field(ui, &summary, "Summary");
    let description = ui.add(
        egui::TextEdit::multiline(&mut form.message.description)
            .hint_text("Description")
            .desired_rows(6)
            .desired_width(f32::INFINITY),
    );
    name_field(ui, &description, "Description");

    if let Some(job) = &mut form.job {
        if let Some(succeeded) = job.show(ui, view) {
            form.job = None;
            if succeeded {
                form.initial_message = form.message.clone();
            }
        }
        return;
    }
    let palette = theme::palette(ui);
    // The shortcut goes in the tooltip, a shortcut text would push the label left.
    let button = filled_button(ui, "Update message", palette.primary)
        .min_size(egui::vec2(ui.available_width(), 32.0));
    // A button aligns its label as its parent layout does.
    let clicked = ui
        .vertical_centered(|ui| ui.add_enabled(form.can_reword(), button))
        .inner
        .on_hover_text(ui.ctx().format_shortcut(&REWORD_SHORTCUT))
        .clicked();
    let form_has_focus = summary.has_focus() || description.has_focus();
    let pressed_shortcut =
        form_has_focus && ui.input_mut(|input| input.consume_shortcut(&REWORD_SHORTCUT));
    if (clicked || pressed_shortcut) && form.can_reword() {
        start(ui.ctx(), form, view);
    }
}

/// Names a field for screen readers and the e2e scenarios: its hint only shows while it's empty.
fn name_field(ui: &egui::Ui, field: &egui::Response, name: &str) {
    ui.ctx()
        .accesskit_node_builder(field.id, |node| node.set_label(name));
}

fn start(ctx: &egui::Context, form: &mut RewordForm, view: &ViewContext) {
    let Some(repo) = view.repos.current() else {
        return;
    };
    let git = repo.git();
    let sha = form.sha.clone();
    let message = message_text(&form.message);
    form.job = Some(GitJob::start(
        ctx,
        "Updating the message…",
        "Commit message updated",
        "Reword failed",
        move || {
            let sequence_editor = rebase_plan::sequence_editor()?;
            rebase_plan::reword(&git, &sequence_editor, &sha, &message)
        },
    ));
}

#[cfg(test)]
mod tests;
