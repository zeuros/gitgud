//! Reorders, drops, squashes and rewords the commits above `onto`, then rebases.

use egui::{Id, RichText};
use gitgud_core::rebase_plan;
use gitgud_git::commit::short;
use gitgud_git::interactive_rebase::{
    RebaseAction, RebaseEntry, invalid_rebase_reason, rebase_entries, summary,
};

use super::git_job::{GitJob, filled_button};
use crate::app::ViewContext;
use crate::loader::Loader;
use crate::toasts::Toast;

const BARS: &str = "\u{f0c9}";
const ARROW_UP: &str = "\u{f062}";
const ARROW_DOWN: &str = "\u{f063}";
const WARNING: &str = "\u{f071}";

const ACTIONS: [RebaseAction; 5] = [
    RebaseAction::Pick,
    RebaseAction::Reword,
    RebaseAction::Squash,
    RebaseAction::Fixup,
    RebaseAction::Drop,
];

pub struct InteractiveRebase {
    /// The commit or ref to rebase onto; empty for all of HEAD's history (`git rebase --root`).
    pub onto: String,
    loader: Loader<(Vec<RebaseEntry>, usize)>,
    /// Newest first, as edited; `None` until loaded.
    entries: Option<Vec<RebaseEntry>>,
    merges_count: usize,
    job: Option<GitJob>,
}

impl InteractiveRebase {
    pub fn new(onto: &str) -> Self {
        Self {
            onto: onto.into(),
            loader: Loader::default(),
            entries: None,
            merges_count: 0,
            job: None,
        }
    }

    pub fn title(&self) -> String {
        format!("Interactive rebase onto {}", self.onto_label())
    }

    pub fn show(&mut self, ui: &mut egui::Ui, view: &mut ViewContext) -> bool {
        if let Some(job) = &mut self.job {
            return job.show(ui, view).is_some();
        }
        if self.entries.is_none() {
            return self.load(ui, view);
        }

        ui.label(
            RichText::new(
                "Newest commit first. Drag commits to reorder them. Squash and fixup meld a commit into the \
                 one below (fixup discards its message).",
            )
            .color(crate::theme::palette(ui).text_muted),
        );
        if self.merges_count > 0 {
            let palette = crate::theme::palette(ui);
            ui.colored_label(palette.warning, merges_warning(self.merges_count));
        }
        ui.add_space(6.0);

        let entries = self.entries.as_mut().expect("loaded above");
        let mut moved = None;
        egui::ScrollArea::vertical()
            .max_height(420.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                let entries_count = entries.len();
                for (index, entry) in entries.iter_mut().enumerate() {
                    if let Some(move_to) = entry_row(ui, entry, index, entries_count) {
                        moved = Some(move_to);
                    }
                }
            });
        if let Some((from, to)) = moved {
            move_entry(entries, from, to);
        }

        let invalid_reason = invalid_rebase_reason(entries);
        let mut confirmed = false;
        let mut cancelled = false;
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let palette = crate::theme::palette(ui);
            if let Some(reason) = invalid_reason {
                ui.colored_label(palette.warning, reason);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                confirmed = ui
                    .add_enabled(
                        invalid_reason.is_none(),
                        filled_button(ui, "Rebase", palette.primary),
                    )
                    .clicked();
                cancelled = ui.button("Cancel").clicked();
            });
        });
        if cancelled {
            return true;
        }
        if confirmed {
            self.start(ui.ctx(), view);
        }
        false
    }

    fn base(&self) -> Option<String> {
        (!self.onto.is_empty()).then(|| self.onto.clone())
    }

    fn onto_label(&self) -> String {
        onto_label(&self.onto)
    }

    /// Loads the commits to offer; true when there's nothing to show.
    fn load(&mut self, ui: &mut egui::Ui, view: &mut ViewContext) -> bool {
        if !self.loader.is_for("entries") {
            let Some(repo) = view.repos.current() else {
                return true;
            };
            let git = repo.git();
            let base = self.base();
            self.loader.load(ui.ctx(), "entries".into(), move || {
                rebase_entries(&git, base.as_deref()).map_err(|error| error.to_string())
            });
        }
        match self.loader.result() {
            None => {
                ui.spinner();
                false
            }
            Some(Err(error)) => {
                view.toasts
                    .push(Toast::error("Couldn't read the commits to rebase").with_detail(error));
                true
            }
            Some(Ok((entries, _))) if entries.is_empty() => {
                view.toasts.push(Toast::info(format!(
                    "No commit to rebase onto {}",
                    self.onto_label()
                )));
                true
            }
            Some(Ok((entries, merges_count))) => {
                self.merges_count = *merges_count;
                self.entries = Some(entries.clone());
                false
            }
        }
    }

    fn start(&mut self, ctx: &egui::Context, view: &mut ViewContext) {
        let (Some(repo), Some(entries)) = (view.repos.current(), self.entries.clone()) else {
            return;
        };
        let git = repo.git();
        let base = self.base();
        let label = self.onto_label();
        self.job = Some(GitJob::start(
            ctx,
            format!("Rebasing onto {label}…"),
            format!("Rebased onto {label}"),
            "Rebase failed",
            move || {
                let sequence_editor = rebase_plan::sequence_editor()?;
                rebase_plan::interactive_rebase(&git, &sequence_editor, base.as_deref(), &entries)
            },
        ));
    }
}

/// One commit's row: drag handle, move buttons, action, commit and, when rewording, its message.
/// Returns a move asked for, `(from, to)`.
fn entry_row(
    ui: &mut egui::Ui,
    entry: &mut RebaseEntry,
    index: usize,
    entries_count: usize,
) -> Option<(usize, usize)> {
    let palette = crate::theme::palette(ui);
    let mut moved = None;
    let frame = egui::Frame::new().inner_margin(egui::Margin::symmetric(4, 2));
    let (_, dropped_index) = ui.dnd_drop_zone::<usize, _>(frame, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.dnd_drag_source(Id::NULL.with(("rebase_entry", &entry.sha)), index, |ui| {
                ui.label(RichText::new(BARS).color(palette.text_muted))
            })
            .response
            .on_hover_cursor(egui::CursorIcon::Grab);
            if ui
                .add_enabled(index > 0, egui::Button::new(ARROW_UP).small())
                .on_hover_text("Move up")
                .clicked()
            {
                moved = Some((index, index - 1));
            }
            if ui
                .add_enabled(
                    index + 1 < entries_count,
                    egui::Button::new(ARROW_DOWN).small(),
                )
                .on_hover_text("Move down")
                .clicked()
            {
                moved = Some((index, index + 1));
            }
            egui::ComboBox::from_id_salt(("rebase_action", &entry.sha))
                .width(90.0)
                .selected_text(action_label(entry.action))
                .show_ui(ui, |ui| {
                    for action in ACTIONS {
                        ui.selectable_value(&mut entry.action, action, action_label(action));
                    }
                });
            ui.label(RichText::new(short(&entry.sha)).monospace());
            let mut summary_text = RichText::new(summary(&entry.message));
            if entry.action == RebaseAction::Drop {
                summary_text = summary_text.strikethrough().color(palette.text_muted);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(RichText::new(&entry.author).color(palette.text_muted));
                ui.add(egui::Label::new(summary_text).truncate())
                    .on_hover_text(&entry.message);
            });
        });
        if entry.action == RebaseAction::Reword {
            ui.add(
                egui::TextEdit::multiline(&mut entry.message)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY),
            );
        }
    });
    dropped_index.map(|from| (*from, index)).or(moved)
}

fn action_label(action: RebaseAction) -> &'static str {
    match action {
        RebaseAction::Pick => "Pick",
        RebaseAction::Reword => "Reword",
        RebaseAction::Squash => "Squash",
        RebaseAction::Fixup => "Fixup",
        RebaseAction::Drop => "Drop",
    }
}

/// `onto` as the title names it: a sha shortened, the root when empty.
fn onto_label(onto: &str) -> String {
    if onto.is_empty() {
        "the root".into()
    } else if onto.len() == 40 && onto.chars().all(|char| char.is_ascii_hexdigit()) {
        short(onto).into()
    } else {
        onto.into()
    }
}

fn merges_warning(merges_count: usize) -> String {
    let commits = if merges_count > 1 {
        "commits are"
    } else {
        "commit is"
    };
    format!(
        "{WARNING} {merges_count} merge {commits} left out: the rebased history will be linear."
    )
}

/// Moves the entry at `from` to `to`, shifting the ones between.
fn move_entry<T>(entries: &mut Vec<T>, from: usize, to: usize) {
    if from >= entries.len() || to >= entries.len() || from == to {
        return;
    }
    let entry = entries.remove(from);
    entries.insert(to, entry);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_an_entry_down_and_up() {
        let mut entries = vec!['a', 'b', 'c', 'd'];
        move_entry(&mut entries, 0, 2);
        assert_eq!(entries, ['b', 'c', 'a', 'd']);
        move_entry(&mut entries, 3, 0);
        assert_eq!(entries, ['d', 'b', 'c', 'a']);
    }

    #[test]
    fn ignores_a_move_out_of_range() {
        let mut entries = vec!['a', 'b'];
        move_entry(&mut entries, 0, 2);
        move_entry(&mut entries, 1, 1);
        assert_eq!(entries, ['a', 'b']);
    }

    #[test]
    fn names_onto_shortly() {
        assert_eq!(onto_label(""), "the root");
        assert_eq!(onto_label("main"), "main");
        assert_eq!(
            onto_label(&"ab12cd".repeat(7)[..40]),
            short(&"ab12cd".repeat(7))
        );
    }

    #[test]
    fn warns_about_left_out_merges() {
        assert!(merges_warning(1).contains("1 merge commit is left out"));
        assert!(merges_warning(2).contains("2 merge commits are left out"));
    }
}
