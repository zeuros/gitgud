//! The commit form: summary, description, amend and fixup toggles, its rules and the `git commit` it runs.

use egui::{Key, KeyboardShortcut, Modifiers, RichText};

use crate::theme;

/// Git's conventions for a summary: about 50 characters, at most 72.
const SUMMARY_LENGTH_SHOWN_FROM: usize = 40;
const SUMMARY_LENGTH_ADVISED: usize = 50;
pub const SUMMARY_LENGTH_MAX: usize = 72;
const COMMIT_SHORTCUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Enter);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CommitMessage {
    pub summary: String,
    pub description: String,
}

impl CommitMessage {
    pub fn new(summary: impl Into<String>, description: impl Into<String>) -> Self {
        Self {
            summary: summary.into(),
            description: description.into(),
        }
    }
}

/// What the commit button needs to know of the repository.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CommitReadiness {
    pub staged_count: usize,
    pub conflicted_count: usize,
    /// HEAD points to a commit: false on an unborn branch.
    pub has_head: bool,
    pub is_amending: bool,
    pub is_picking_fixup_target: bool,
}

/// A summary is required and no conflict may remain; a commit needs staged changes,
/// an amend only a commit to amend (it may just reword it).
pub fn can_commit(message: &CommitMessage, readiness: CommitReadiness) -> bool {
    if message.summary.trim().is_empty() || readiness.conflicted_count > 0 {
        return false;
    }
    if readiness.is_amending {
        readiness.has_head
    } else {
        readiness.staged_count > 0
    }
}

/// `git commit` with the summary and, when there is one, the description as a second paragraph.
pub fn commit_args(message: &CommitMessage, is_amending: bool) -> Vec<String> {
    let mut args = vec!["commit".to_string()];
    if is_amending {
        args.push("--amend".to_string());
    }
    args.extend(["-m".to_string(), message.summary.trim().to_string()]);
    let description = message.description.trim();
    if !description.is_empty() {
        args.extend(["-m".to_string(), description.to_string()]);
    }
    args
}

/// The message git prepared for an operation stopped on a conflict (`MERGE_MSG`), its comment lines left out.
pub fn message_from_merge_msg(merge_msg: &str) -> CommitMessage {
    let mut lines = merge_msg.lines().filter(|line| !line.starts_with('#'));
    let summary = lines.next().unwrap_or_default().to_string();
    let description = lines.collect::<Vec<_>>().join("\n").trim().to_string();
    CommitMessage {
        summary,
        description,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SummaryLength {
    Fine,
    /// Over the advised length.
    Long,
    /// Over the maximum.
    TooLong,
}

/// The summary's length when it's worth showing, and how it compares to git's conventions.
pub fn summary_length_hint(summary: &str) -> Option<(usize, SummaryLength)> {
    let length = summary.chars().count();
    if length <= SUMMARY_LENGTH_SHOWN_FROM {
        return None;
    }
    let level = if length > SUMMARY_LENGTH_MAX {
        SummaryLength::TooLong
    } else if length > SUMMARY_LENGTH_ADVISED {
        SummaryLength::Long
    } else {
        SummaryLength::Fine
    };
    Some((length, level))
}

/// What the user did in the form.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FormResponse {
    pub toggled_amend: bool,
    pub toggled_fixup_picking: bool,
    pub committed: bool,
}

/// Draws the form filling `ui`.
pub fn show(
    ui: &mut egui::Ui,
    message: &mut CommitMessage,
    readiness: CommitReadiness,
) -> FormResponse {
    let palette = theme::palette(ui);
    let mut response = FormResponse::default();
    let is_ready = can_commit(message, readiness);

    ui.horizontal(|ui| {
        ui.strong("Commit message");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let amend = ui
                .add_enabled(
                    readiness.has_head,
                    egui::Button::selectable(readiness.is_amending, "\u{f040} Amend").small(),
                )
                .on_hover_text("Changes the last commit instead of making a new one");
            response.toggled_amend = amend.clicked();
            let fixup = ui
                .add_enabled(
                    readiness.has_head && readiness.staged_count > 0,
                    egui::Button::selectable(readiness.is_picking_fixup_target, "\u{f0ad} Fixup")
                        .small(),
                )
                .on_hover_text("Adds the staged changes to a past commit: click it in the log");
            response.toggled_fixup_picking = fixup.clicked();
        });
    });

    let summary = ui.add(
        egui::TextEdit::singleline(&mut message.summary)
            .hint_text("Summary")
            .desired_width(f32::INFINITY),
    );
    if let Some((length, level)) = summary_length_hint(&message.summary) {
        let color = match level {
            SummaryLength::Fine => palette.text_muted,
            SummaryLength::Long => palette.warning,
            SummaryLength::TooLong => palette.danger,
        };
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            ui.label(
                RichText::new(format!("{length}/{SUMMARY_LENGTH_MAX}"))
                    .small()
                    .color(color),
            );
        });
    }

    let button_height = ui.spacing().interact_size.y + 4.0;
    let description_height =
        (ui.available_height() - button_height - ui.spacing().item_spacing.y).max(40.0);
    let description = crate::scrollbars::show(
        ui,
        egui::ScrollArea::vertical()
            .id_salt("commit_description")
            .max_height(description_height)
            .auto_shrink([false, true]),
        |ui| {
            ui.add_sized(
                [ui.available_width(), description_height],
                egui::TextEdit::multiline(&mut message.description).hint_text("Description"),
            )
        },
    )
    .inner;

    let label = if readiness.is_amending {
        "Amend last commit"
    } else {
        "Commit staged changes"
    };
    let button = egui::Button::new(RichText::new(label).color(palette.primary_text))
        .fill(palette.primary)
        .shortcut_text(ui.ctx().format_shortcut(&COMMIT_SHORTCUT))
        .min_size(egui::vec2(ui.available_width(), button_height));
    let commit = ui.add_enabled(is_ready, button);

    let form_has_focus = summary.has_focus() || description.has_focus();
    let pressed_shortcut =
        form_has_focus && ui.input_mut(|input| input.consume_shortcut(&COMMIT_SHORTCUT));
    response.committed = commit.clicked() || (pressed_shortcut && is_ready);
    response
}

#[cfg(test)]
mod tests;
