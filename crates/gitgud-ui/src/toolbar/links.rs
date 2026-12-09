//! The update-available button, shown once a newer release is found, and the "Report an issue" button.

use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant, SystemTime};

use egui::{Button, RichText, Ui};
use gitgud_core::history::{CommandHistory, CommandRecord};
use gitgud_core::persistence::JsonFile;
use gitgud_core::report_issue::{Environment, report_issue_url};
use gitgud_core::update_check::{
    Release, Target, UpdateCheckState, check_for_update, download_url, is_check_due, is_newer,
};

use crate::theme;

const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");
const STATE_FILE_NAME: &str = "update_check.json";
/// The daily check's due time is looked at this often.
const DUE_LOOK_INTERVAL: Duration = Duration::from_secs(60 * 60);
const REPORTED_GIT_COMMANDS: usize = 10;

const BUG: &str = "\u{f188}";
const DOWNLOAD: &str = "\u{f019}";

/// What the worker thread found; `release` is `None` when no check was due or it failed (offline).
struct Checked {
    target: Target,
    release: Option<Option<Release>>,
}

#[derive(Default)]
pub struct Links {
    state: UpdateCheckState,
    file: Option<JsonFile>,
    target: Option<Target>,
    checking: Option<Receiver<Checked>>,
    next_due_look: Option<Instant>,
}

impl Links {
    /// Looks the release up once a day, off the UI thread.
    fn update(&mut self, ctx: &egui::Context) {
        if let Some(receiver) = &self.checking
            && let Ok(checked) = receiver.try_recv()
        {
            self.checking = None;
            self.target = Some(checked.target);
            if let Some(release) = checked.release {
                self.state.release = release;
            }
            if let Some(file) = &mut self.file {
                let _ = file.save(&self.state);
            }
        }
        let now = Instant::now();
        if self.checking.is_some() || self.next_due_look.is_some_and(|at| at > now) {
            return;
        }
        if self.next_due_look.is_none() {
            self.file = JsonFile::in_config_dir(STATE_FILE_NAME);
            if let Some(file) = &mut self.file {
                self.state = file.load();
            }
            self.state.release = self
                .state
                .release
                .take()
                .filter(|release| is_newer(&release.version, CURRENT_VERSION));
        }
        self.next_due_look = Some(now + DUE_LOOK_INTERVAL);
        let is_due = is_check_due(self.state.last_checked_at, SystemTime::now());
        if is_due {
            self.state.last_checked_at = Some(SystemTime::now());
        }
        let (sender, receiver) = channel();
        let repaint_ctx = ctx.clone();
        std::thread::spawn(move || {
            let release = is_due
                .then(|| check_for_update(CURRENT_VERSION).ok())
                .flatten();
            let target = Target::running();
            let _ = sender.send(Checked { target, release });
            repaint_ctx.request_repaint();
        });
        self.checking = Some(receiver);
    }
}

/// Draws the buttons, right to left.
pub fn show(ui: &mut Ui, links: &mut Links, history: &CommandHistory) {
    links.update(ui.ctx());
    if ui.button(BUG).on_hover_text("Report an issue").clicked() {
        let url = report_issue_url(
            &environment(links.target.as_ref()),
            &git_command_lines(&history.records()),
        );
        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
    }
    let Some(release) = &links.state.release else {
        return;
    };
    let palette = theme::palette(ui);
    let button =
        Button::new(RichText::new(format!("{DOWNLOAD}  Update")).color(palette.primary_text))
            .fill(palette.primary);
    if ui
        .add(button)
        .on_hover_text(format!("Update available: v{}", release.version))
        .clicked()
    {
        let target = links.target.clone().unwrap_or(Target::Other);
        let url = download_url(release, &target).to_string();
        ui.ctx().open_url(egui::OpenUrl::new_tab(url));
    }
}

fn environment(target: Option<&Target>) -> Environment {
    Environment {
        app_version: CURRENT_VERSION.into(),
        package_format: target.and_then(Target::package_format).map(String::from),
        os: std::env::consts::OS.into(),
        arch: std::env::consts::ARCH.into(),
    }
}

/// The latest commands, oldest first, as `[time] ok: git args`.
pub fn git_command_lines(records: &[CommandRecord]) -> Vec<String> {
    records
        .iter()
        .take(REPORTED_GIT_COMMANDS)
        .rev()
        .map(|record| {
            let time = jiff::Timestamp::try_from(record.timestamp)
                .map(|timestamp| timestamp.to_string())
                .unwrap_or_default();
            let outcome = if record.success { "ok" } else { "failed" };
            format!("[{time}] {outcome}: git {}", record.args.join(" "))
        })
        .collect()
}

#[cfg(test)]
mod tests;
