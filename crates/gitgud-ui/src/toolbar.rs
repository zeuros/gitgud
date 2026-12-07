//! The toolbar above a repository: the checked out branch, push, pull, stash, pop, fetch, undo and redo,
//! the operation stopped in progress, the command history, settings, zoom, the update and issue report buttons.

mod buttons;
mod facts;
mod links;

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, SystemTime};

use egui::{Align, Button, Layout, Margin, Rect, RichText, Spinner, Ui, UiBuilder};
use gitgud_core::repos::{Refresh, Repo};

use crate::app::{UiAction, ViewContext};
use crate::dialogs::Dialog;
use crate::dialogs::behind_remote::BehindRemote;
use crate::dialogs::settings::SettingsDialog;
use crate::dialogs::shell_history::ShellHistory;
use crate::shortcuts::{
    SETTINGS_SHORTCUT, SHELL_HISTORY_SHORTCUT, ZOOM_PERCENTS, set_zoom_percent,
};
use crate::toasts::Toast;
use crate::{fonts, theme};
use buttons::{
    SHORTCUTS, ToolbarAction, ago, git_command, is_enabled, operation_actions, shortcut_of,
    still_running,
};
use facts::{Facts, FactsLoader};

pub const HEIGHT: f32 = 44.0;
const GAP: f32 = 16.0;

const ARROW_UP: &str = "\u{f062}";
const ARROW_DOWN: &str = "\u{f063}";
const INBOX: &str = "\u{f01c}";
const HISTORY: &str = "\u{f1da}";
const REPEAT: &str = "\u{f01e}";
const PLAY: &str = "\u{f04b}";
const FORWARD: &str = "\u{f04e}";
const TERMINAL: &str = "\u{f120}";
const SEARCH: &str = "\u{f002}";
const CHECK: &str = "\u{f00c}";

/// The view's state kept between frames.
#[derive(Default)]
pub struct Toolbar {
    facts: FactsLoader,
    /// The action whose button spins; the others wait for it.
    running: Option<ToolbarAction>,
    /// What undo or redo did, or why it failed.
    undo_answer: Option<Receiver<Result<String, String>>>,
    /// The centered buttons' width last frame.
    buttons_width: f32,
    links: links::Links,
}

pub fn show(ui: &mut Ui, state: &mut Toolbar, view: &mut ViewContext) {
    let repos = view.repos;
    let Some(repo) = repos.current() else { return };

    let undo_answered = receive_undo_answer(state, view);
    state.running = still_running(state.running, view.is_refreshing, undo_answered);
    let facts = state.facts.update(ui.ctx(), repo).clone();
    if facts.last_fetched_at.is_some() {
        ui.ctx().request_repaint_after(Duration::from_secs(1));
    }

    let mut clicked = shortcut_pressed(ui);
    let mut window_choice = None;
    let zoom_percent = (view.settings.zoom_factor * 100.0).round() as u32;
    let palette = theme::palette(ui);
    egui::Panel::top("toolbar")
        .exact_size(HEIGHT)
        .frame(
            egui::Frame::new()
                .fill(palette.chrome)
                .inner_margin(Margin::symmetric(12, 0)),
        )
        .show(ui, |ui| {
            let bar = ui.max_rect();
            let row = |rect: Rect, layout| UiBuilder::new().max_rect(rect).layout(layout);
            let head_badge_right = ui
                .scope_builder(row(bar, Layout::left_to_right(Align::Center)), |ui| {
                    head_badge(ui, repo)
                })
                .response
                .rect
                .right();
            let window_buttons_left = ui
                .scope_builder(row(bar, Layout::right_to_left(Align::Center)), |ui| {
                    window_choice = zoom_menu(ui, zoom_percent).or(window_buttons(ui));
                    links::show(ui, &mut state.links, view.history);
                    if view.is_refreshing {
                        ui.add(Spinner::new().size(16.0))
                            .on_hover_text("Running git…");
                    }
                })
                .response
                .rect
                .left();

            // Centered in the window, unless that would cover the head badge.
            let left = (bar.center().x - state.buttons_width / 2.0).max(head_badge_right + GAP);
            let rect = Rect::from_x_y_ranges(left..=window_buttons_left - GAP, bar.y_range());
            let buttons = Buttons {
                repo,
                facts: &facts,
                running: state.running,
            };
            let response =
                ui.scope_builder(row(rect, Layout::left_to_right(Align::Center)), |ui| {
                    if let Some(action) = buttons.show(ui) {
                        clicked = Some(action);
                    }
                });
            let buttons_width = response.response.rect.width();
            if buttons_width != state.buttons_width {
                state.buttons_width = buttons_width;
                ui.ctx().request_discard("toolbar buttons resized");
            }
        });

    match window_choice {
        Some(WindowChoice::Dialog(dialog)) => view.open_dialog(*dialog),
        Some(WindowChoice::ZoomPercent(percent)) => set_zoom_percent(view, percent),
        None => {}
    }
    let Some(action) = clicked else { return };
    if is_enabled(action, repo, &facts, state.running) {
        run(ui.ctx(), state, view, repo, &facts, action);
    }
}

/// A toolbar shortcut pressed outside text fields.
fn shortcut_pressed(ui: &Ui) -> Option<ToolbarAction> {
    if ui.ctx().egui_wants_keyboard_input() {
        return None;
    }
    ui.input_mut(|input| {
        SHORTCUTS
            .iter()
            .find(|(shortcut, _)| input.consume_shortcut(shortcut))
            .map(|(_, action)| *action)
    })
}

/// The checked out branch, or the commit of a detached HEAD, and the linked worktree git runs in.
fn head_badge(ui: &mut Ui, repo: &Repo) {
    if let Some(worktree_path) = &repo.active_worktree_path {
        let worktree_name = worktree_path.file_name().map_or_else(
            || worktree_path.to_string_lossy(),
            |name| name.to_string_lossy(),
        );
        ui.label(format!("{}  {worktree_name}", fonts::FOLDER_OPEN))
            .on_hover_text(format!("Linked worktree {}", worktree_path.display()));
    }
    let head = match (repo.head_branch(), repo.head_sha()) {
        (Some(branch), _) => branch.name.clone(),
        (None, Some(sha)) => format!("{} (detached HEAD)", &sha[..sha.len().min(7)]),
        (None, None) => "No commits yet".to_string(),
    };
    ui.label(
        RichText::new(format!("{}  {head}", fonts::BRANCH))
            .family(egui::FontFamily::Name(fonts::SEMIBOLD.into())),
    );
}

/// What the window-wide buttons ask for.
enum WindowChoice {
    Dialog(Box<Dialog>),
    ZoomPercent(u32),
}

/// The command history and settings buttons.
fn window_buttons(ui: &mut Ui) -> Option<WindowChoice> {
    let with_shortcut = |ui: &Ui, tooltip: &str, shortcut| {
        format!("{tooltip} ({})", ui.ctx().format_shortcut(&shortcut))
    };
    let history_tooltip = with_shortcut(ui, "Git command history", SHELL_HISTORY_SHORTCUT);
    if ui.button(TERMINAL).on_hover_text(history_tooltip).clicked() {
        return Some(WindowChoice::Dialog(Box::new(Dialog::ShellHistory(
            ShellHistory::default(),
        ))));
    }
    let settings_tooltip = with_shortcut(ui, "Settings", SETTINGS_SHORTCUT);
    if ui
        .button(fonts::SETTINGS)
        .on_hover_text(settings_tooltip)
        .clicked()
    {
        return Some(WindowChoice::Dialog(Box::new(Dialog::Settings(
            SettingsDialog::default(),
        ))));
    }
    None
}

/// The zoom level, with a menu of the others.
fn zoom_menu(ui: &mut Ui, zoom_percent: u32) -> Option<WindowChoice> {
    let mut chosen = None;
    ui.menu_button(format!("{SEARCH}  {zoom_percent}%"), |ui| {
        for percent in ZOOM_PERCENTS {
            let mark = if percent == zoom_percent {
                CHECK
            } else {
                "   "
            };
            if ui.button(format!("{mark}  {percent}%")).clicked() {
                chosen = Some(WindowChoice::ZoomPercent(percent));
                ui.close();
            }
        }
    })
    .response
    .on_hover_text("Zoom");
    chosen
}

struct Buttons<'a> {
    repo: &'a Repo,
    facts: &'a Facts,
    running: Option<ToolbarAction>,
}

impl Buttons<'_> {
    /// Draws the buttons; returns the one clicked.
    fn show(&self, ui: &mut Ui) -> Option<ToolbarAction> {
        let mut clicked = None;
        let mut button = |ui: &mut Ui, action: ToolbarAction, text: String, tooltip: String| {
            if self.button(ui, action, text, tooltip) {
                clicked = Some(action);
            }
        };

        if let Some(operation) = self.repo.data().operation_in_progress {
            ui.label(
                RichText::new(format!("{} in progress", operation.label()))
                    .color(theme::palette(ui).warning),
            );
            for action in operation_actions(operation) {
                let (icon, label) = match action {
                    ToolbarAction::ContinueOperation => (PLAY, "Continue"),
                    ToolbarAction::SkipOperation => (FORWARD, "Skip"),
                    _ => (fonts::CLOSE, "Abort"),
                };
                let tooltip = format!("{label} the {}", operation.label().to_lowercase());
                button(ui, action, format!("{icon}  {label}"), tooltip);
            }
            ui.separator();
        }

        let counts = self.facts.head_counts.unwrap_or_default();
        button(
            ui,
            ToolbarAction::Push,
            with_count(ARROW_UP, "Push", counts.ahead),
            self.push_tooltip(),
        );
        button(
            ui,
            ToolbarAction::Pull,
            with_count(ARROW_DOWN, "Pull", counts.behind),
            self.pull_tooltip(),
        );
        ui.separator();
        button(
            ui,
            ToolbarAction::Stash,
            format!("{}  Stash", fonts::STASH),
            "Stash all changes, untracked files included".into(),
        );
        button(
            ui,
            ToolbarAction::Pop,
            format!("{INBOX}  Pop"),
            "Pop the latest stash".into(),
        );
        ui.separator();
        let fetched_ago = self.facts.last_fetched_at.map(|at| {
            let elapsed = SystemTime::now().duration_since(at).unwrap_or_default();
            format!("  {}", ago(elapsed))
        });
        button(
            ui,
            ToolbarAction::Fetch,
            format!(
                "{}  Fetch{}",
                fonts::REFRESH,
                fetched_ago.unwrap_or_default()
            ),
            "Fetch from all remotes, forgetting the branches they deleted".into(),
        );
        ui.separator();
        let undo = &self.facts.undo;
        button(
            ui,
            ToolbarAction::Undo,
            HISTORY.into(),
            undo.undo_label.clone().unwrap_or("Nothing to undo".into()),
        );
        button(
            ui,
            ToolbarAction::Redo,
            REPEAT.into(),
            undo.redo_label.clone().unwrap_or("Nothing to redo".into()),
        );
        clicked
    }

    /// A button with a spinner while its action runs; the tooltip names the shortcut.
    fn button(&self, ui: &mut Ui, action: ToolbarAction, text: String, tooltip: String) -> bool {
        let enabled = is_enabled(action, self.repo, self.facts, self.running);
        if self.running == Some(action) {
            ui.add(Spinner::new().size(14.0));
        }
        let tooltip = match shortcut_of(action) {
            Some(shortcut) => format!("{tooltip} ({})", ui.ctx().format_shortcut(&shortcut)),
            None => tooltip,
        };
        ui.add_enabled(enabled, Button::new(text))
            .on_hover_text(&tooltip)
            .on_disabled_hover_text(&tooltip)
            .clicked()
    }

    fn push_tooltip(&self) -> String {
        let Some(branch) = self.repo.head_branch() else {
            return "Push: no branch is checked out".into();
        };
        match (&branch.upstream, self.facts.head_counts) {
            (None, _) => format!("Push: {} has no upstream yet", branch.name),
            (Some(upstream), Some(counts)) if counts.behind > 0 => {
                format!(
                    "Push: {upstream} has commits {} lacks, choose how to reconcile",
                    branch.name
                )
            }
            (Some(upstream), _) => format!("Push {} to {upstream}", branch.name),
        }
    }

    fn pull_tooltip(&self) -> String {
        match self
            .repo
            .head_branch()
            .and_then(|branch| branch.upstream.as_ref())
        {
            Some(upstream) => format!("Pull {upstream}"),
            None => "Pull: the checked out branch has no upstream".into(),
        }
    }
}

/// "Push 3": what the upstream lacks, or has that the branch lacks.
fn with_count(icon: &str, label: &str, count: u32) -> String {
    if count == 0 {
        format!("{icon}  {label}")
    } else {
        format!("{icon}  {label} {count}")
    }
}

fn run(
    ctx: &egui::Context,
    state: &mut Toolbar,
    view: &mut ViewContext,
    repo: &Repo,
    facts: &Facts,
    action: ToolbarAction,
) {
    match action {
        ToolbarAction::Push if facts.head_counts.is_some_and(|counts| counts.behind > 0) => {
            // Git would reject it: asks how to reconcile instead.
            let Some(branch) = repo.head_branch() else {
                return;
            };
            let Some(upstream) = &branch.upstream else {
                return;
            };
            let is_diverged = facts.head_counts.is_some_and(|counts| counts.ahead > 0);
            view.open_dialog(Dialog::BehindRemote(BehindRemote::new(
                &branch.name,
                upstream,
                is_diverged,
                None,
            )));
        }
        ToolbarAction::Refresh => view.actions.push(UiAction::Refresh(Refresh::All)),
        ToolbarAction::Undo | ToolbarAction::Redo => {
            let git = repo.git();
            let history = Arc::clone(view.history);
            let repaint_ctx = ctx.clone();
            let (sender, receiver) = channel();
            std::thread::spawn(move || {
                let result = if action == ToolbarAction::Undo {
                    gitgud_core::undo::undo(&git, &history)
                } else {
                    gitgud_core::undo::redo(&git, &history)
                };
                let _ = sender.send(result.map_err(|error| error.to_string()));
                repaint_ctx.request_repaint();
            });
            state.undo_answer = Some(receiver);
            state.running = Some(action);
        }
        _ => {
            let Some((args, refresh)) = git_command(action, repo) else {
                return;
            };
            view.actions.push(UiAction::Git { args, refresh });
            state.running = Some(action);
        }
    }
}

/// Toasts what undo or redo did and reloads everything; whether it answered.
fn receive_undo_answer(state: &mut Toolbar, view: &mut ViewContext) -> bool {
    let Some(receiver) = &state.undo_answer else {
        return false;
    };
    let answer = match receiver.try_recv() {
        Ok(answer) => answer,
        Err(TryRecvError::Empty) => return false,
        Err(TryRecvError::Disconnected) => Err("It stopped without an answer".into()),
    };

    state.undo_answer = None;
    let what = if state.running == Some(ToolbarAction::Redo) {
        "Redo"
    } else {
        "Undo"
    };
    view.toasts.push(match answer {
        Ok(label) => Toast::success(label),
        Err(error) => Toast::error(format!("{what} failed")).with_detail(error),
    });
    view.actions.push(UiAction::Refresh(Refresh::All));
    true
}
