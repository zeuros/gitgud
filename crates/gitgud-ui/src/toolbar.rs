//! The toolbar above a repository: the checked out branch, push, pull, stash, pop, fetch, undo and redo,
//! the operation stopped in progress, the command history, settings, zoom, the update and issue report buttons.

mod animated_icon;
mod badges;
mod buttons;
mod facts;
mod links;
mod running_graph;

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, SystemTime};

use egui::{Align, Layout, Margin, Rect, Response, RichText, Ui, UiBuilder, vec2};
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
use crate::{fonts, theme, titlebar};
use badges::{count_bubble, head_badge};
use buttons::{
    SHORTCUTS, ToolbarAction, abort_stash_apply_steps, action_of_command, ago, git_command,
    is_enabled, operation_actions, shortcut_of, still_running,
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
            // Over the tabs, level with them, in the title bar right above.
            let loader_center =
                bar.center_top() - vec2(0.0, titlebar::HEIGHT - titlebar::TABS_CENTER_Y);
            if let Some(loader) = running_graph::show(ui, loader_center, view.is_refreshing) {
                loader.on_hover_text("Running git…");
            }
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
                })
                .response
                .rect
                .left();

            // Centered in the window, unless that would cover the head badge.
            let left = (bar.center().x - state.buttons_width / 2.0).max(head_badge_right + GAP);
            let rect = Rect::from_x_y_ranges(left..=window_buttons_left - GAP, bar.y_range());
            let moving_actions: Vec<ToolbarAction> = state
                .running
                .into_iter()
                .chain(
                    view.running_git_commands
                        .iter()
                        .filter_map(|args| action_of_command(args)),
                )
                .collect();
            let buttons = Buttons {
                repo,
                facts: &facts,
                running: state.running,
                moving_actions: &moving_actions,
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
    /// The actions whose icon moves: the one clicked and those started from elsewhere.
    moving_actions: &'a [ToolbarAction],
}

impl Buttons<'_> {
    /// Draws the buttons; returns the one clicked.
    fn show(&self, ui: &mut Ui) -> Option<ToolbarAction> {
        let mut clicked = None;
        let mut button =
            |ui: &mut Ui, action: ToolbarAction, icon: &str, label: String, tooltip: String| {
                let response = self.button(ui, action, icon, label, tooltip);
                if response.clicked() {
                    clicked = Some(action);
                }
                response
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
                button(ui, action, icon, label.into(), tooltip);
            }
            ui.separator();
        } else if is_enabled(
            ToolbarAction::AbortStashApply,
            self.repo,
            self.facts,
            self.running,
        ) {
            ui.label(RichText::new("Stash conflicts").color(theme::palette(ui).warning));
            button(
                ui,
                ToolbarAction::AbortStashApply,
                fonts::CLOSE,
                "Abort".into(),
                "Restore the conflicted files to HEAD; the stash is kept".into(),
            );
            ui.separator();
        }

        let push_counts = self.facts.push_counts.unwrap_or_default();
        let pull_counts = self.facts.pull_counts.unwrap_or_default();
        let push = button(
            ui,
            ToolbarAction::Push,
            ARROW_UP,
            "Push".into(),
            self.push_tooltip(),
        );
        count_bubble(ui, &push, push_counts.ahead);
        let pull = button(
            ui,
            ToolbarAction::Pull,
            ARROW_DOWN,
            "Pull".into(),
            self.pull_tooltip(),
        );
        count_bubble(ui, &pull, pull_counts.behind);
        ui.separator();
        button(
            ui,
            ToolbarAction::Stash,
            fonts::STASH,
            "Stash".into(),
            "Stash all changes, untracked files included".into(),
        );
        button(
            ui,
            ToolbarAction::Pop,
            INBOX,
            "Pop".into(),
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
            fonts::REFRESH,
            format!("Fetch{}", fetched_ago.unwrap_or_default()),
            "Fetch".into(),
        );
        ui.separator();
        let undo = &self.facts.undo;
        button(
            ui,
            ToolbarAction::Undo,
            HISTORY,
            String::new(),
            undo.undo_label.clone().unwrap_or("Nothing to undo".into()),
        );
        button(
            ui,
            ToolbarAction::Redo,
            REPEAT,
            String::new(),
            undo.redo_label.clone().unwrap_or("Nothing to redo".into()),
        );
        clicked
    }

    /// A button whose icon moves while its action runs; the tooltip names the shortcut.
    fn button(
        &self,
        ui: &mut Ui,
        action: ToolbarAction,
        icon: &str,
        label: String,
        tooltip: String,
    ) -> Response {
        let enabled = is_enabled(action, self.repo, self.facts, self.running);
        let tooltip = match shortcut_of(action) {
            Some(shortcut) => format!("{tooltip} ({})", ui.ctx().format_shortcut(&shortcut)),
            None => tooltip,
        };
        ui.add_enabled_ui(enabled, |ui| {
            let is_moving = self.moving_actions.contains(&action);
            animated_icon::button(ui, action, icon, label, is_moving)
        })
        .inner
        .on_hover_text(&tooltip)
        .on_disabled_hover_text(&tooltip)
    }

    fn push_tooltip(&self) -> String {
        let Some(branch) = self.repo.head_branch() else {
            return "Push: no branch is checked out".into();
        };
        match (&branch.push_target, self.facts.push_counts) {
            (None, _) => format!("Push: {} has no upstream yet", branch.name),
            (Some(push_target), Some(counts)) if counts.behind > 0 => {
                format!(
                    "Push: {push_target} has commits {} lacks, choose how to reconcile",
                    branch.name
                )
            }
            (Some(push_target), _) => format!("Push {} to {push_target}", branch.name),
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

fn run(
    ctx: &egui::Context,
    state: &mut Toolbar,
    view: &mut ViewContext,
    repo: &Repo,
    facts: &Facts,
    action: ToolbarAction,
) {
    match action {
        ToolbarAction::Push if facts.push_counts.is_some_and(|counts| counts.behind > 0) => {
            // Git would reject it: asks how to reconcile instead.
            let Some(branch) = repo.head_branch() else {
                return;
            };
            let Some(push_target) = &branch.push_target else {
                return;
            };
            let is_diverged = facts.push_counts.is_some_and(|counts| counts.ahead > 0);
            view.open_dialog(Dialog::BehindRemote(BehindRemote::new(
                &branch.name,
                push_target,
                is_diverged,
                None,
            )));
        }
        ToolbarAction::Refresh => view.actions.push(UiAction::Refresh(Refresh::All)),
        ToolbarAction::AbortStashApply => {
            let conflicted_paths: Vec<String> = repo
                .data()
                .work_dir_status
                .conflicted
                .iter()
                .map(|file| file.path.clone())
                .collect();
            let mut list_args = vec!["ls-tree", "-r", "--name-only", "HEAD", "--"];
            list_args.extend(conflicted_paths.iter().map(String::as_str));
            let paths_in_head: Vec<String> = repo
                .git()
                .run(&list_args)
                .map(|output| output.lines().map(str::to_string).collect())
                .unwrap_or_default();
            view.actions.push(UiAction::GitSteps {
                steps: abort_stash_apply_steps(&conflicted_paths, &paths_in_head),
                refresh: Refresh::All,
            });
            state.running = Some(action);
        }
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
