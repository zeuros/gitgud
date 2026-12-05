//! What the dialogs share: their buttons, errors, and work they wait for.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use gitgud_core::history::{CommandHistory, git_action};
use gitgud_git::Git;

/// What the dialog's buttons were clicked for.
#[derive(PartialEq)]
pub enum Footer {
    None,
    Cancel,
    Submit,
}

/// Cancel and a submit button, right-aligned.
pub fn footer(ui: &mut egui::Ui, submit_label: &str, can_submit: bool) -> Footer {
    let palette = crate::theme::palette(ui);
    let mut clicked = Footer::None;
    ui.add_space(8.0);
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        let submit =
            egui::Button::new(egui::RichText::new(submit_label).color(palette.primary_text))
                .fill(palette.primary);
        if ui.add_enabled(can_submit, submit).clicked() {
            clicked = Footer::Submit;
        }
        if ui.add(egui::Button::new("Cancel").frame(false)).clicked() {
            clicked = Footer::Cancel;
        }
    });
    clicked
}

pub fn error_label(ui: &mut egui::Ui, error: &str) {
    ui.colored_label(ui.visuals().error_fg_color, error);
}

/// A spinner and what's being done.
pub fn progress_label(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.spinner();
        ui.label(text);
    });
}

/// Work a dialog waits for, on a worker thread.
pub struct Task<T> {
    receiver: Receiver<T>,
}

impl<T: Send + 'static> Task<T> {
    pub fn spawn(ctx: &egui::Context, work: impl FnOnce() -> T + Send + 'static) -> Self {
        let (sender, receiver) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(work());
            ctx.request_repaint();
        });
        Self { receiver }
    }

    /// The work's result once it ended.
    pub fn result(&self) -> Option<T> {
        self.receiver.try_recv().ok()
    }
}

/// Runs a git action, recorded for history and undo; the error as text.
pub fn run_git(git: &Git, history: &Arc<CommandHistory>, args: &[&str]) -> Result<(), String> {
    git_action(git, history, args)
        .map(|_| ())
        .map_err(|error| error.to_string())
}
