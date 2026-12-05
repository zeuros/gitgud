//! Keyboard shortcuts that act on the whole window: settings, command history, new branch, zoom. Tabs and the
//! toolbar's buttons handle their own.

use egui::{Key, KeyboardShortcut, Modifiers};
use gitgud_core::repos::Refresh;

use crate::app::{UiAction, ViewContext, Views};
use crate::dialogs::Dialog;
use crate::dialogs::prompt::Prompt;
use crate::dialogs::settings::SettingsDialog;
use crate::dialogs::shell_history::ShellHistory;
use crate::reflog::{self, LordReflog};

/// The zoom menu's levels, which Ctrl+= and Ctrl+- step through.
pub const ZOOM_PERCENTS: [u32; 9] = [70, 80, 90, 100, 110, 120, 130, 140, 150];

#[derive(Default)]
pub struct Shortcuts {
    lord_reflog: LordReflog,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WindowAction {
    OpenSettings,
    OpenShellHistory,
    CreateBranch,
    ZoomIn,
    ZoomOut,
    ZoomReset,
}

pub const SETTINGS_SHORTCUT: KeyboardShortcut = command(Key::Comma);
pub const SHELL_HISTORY_SHORTCUT: KeyboardShortcut = shift_command(Key::H);

/// Shift ones first: egui matches a shortcut whatever extra Shift is held.
const SHORTCUTS: [(KeyboardShortcut, WindowAction); 7] = [
    (SHELL_HISTORY_SHORTCUT, WindowAction::OpenShellHistory),
    (shift_command(Key::N), WindowAction::CreateBranch),
    (SETTINGS_SHORTCUT, WindowAction::OpenSettings),
    (command(Key::Equals), WindowAction::ZoomIn),
    (command(Key::Plus), WindowAction::ZoomIn),
    (command(Key::Minus), WindowAction::ZoomOut),
    (command(Key::Num0), WindowAction::ZoomReset),
];

const fn command(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::COMMAND, key)
}

const fn shift_command(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), key)
}

/// Runs the shortcuts pressed this frame, before the views are drawn.
pub fn handle(ui: &mut egui::Ui, views: &mut Views, view: &mut ViewContext) {
    apply_zoom(ui.ctx(), view);
    reflog::show(ui, &mut views.shortcuts.lord_reflog);

    let typing = ui.ctx().egui_wants_keyboard_input();
    if typing || views.dialogs.open.is_some() {
        return;
    }
    reflog::listen(ui, &mut views.shortcuts.lord_reflog);
    let pressed = ui.input_mut(|input| {
        SHORTCUTS
            .iter()
            .find(|(shortcut, _)| input.consume_shortcut(shortcut))
            .map(|(_, action)| *action)
    });
    if let Some(action) = pressed {
        run(action, view);
    }
}

fn run(action: WindowAction, view: &mut ViewContext) {
    match action {
        WindowAction::OpenSettings => view.open_dialog(Dialog::Settings(SettingsDialog::default())),
        WindowAction::OpenShellHistory => {
            view.open_dialog(Dialog::ShellHistory(ShellHistory::default()))
        }
        WindowAction::CreateBranch => {
            let repos = view.repos;
            let Some(head_sha) = repos
                .current()
                .filter(|_| !repos.is_new_tab_selected())
                .and_then(|repo| repo.head_sha())
            else {
                return;
            };
            let args = ["checkout", "-b", "{}", head_sha]
                .map(String::from)
                .to_vec();
            view.open_dialog(Dialog::Prompt(Prompt::new(
                "Create branch",
                "",
                args,
                Refresh::LogsAndBranches,
            )));
        }
        WindowAction::ZoomIn | WindowAction::ZoomOut | WindowAction::ZoomReset => {
            let current_percent = (view.settings.zoom_factor * 100.0).round() as u32;
            let percent = match action {
                WindowAction::ZoomIn => stepped_zoom_percent(current_percent, 1),
                WindowAction::ZoomOut => stepped_zoom_percent(current_percent, -1),
                _ => 100,
            };
            set_zoom_percent(view, percent);
        }
    }
}

/// Saves the zoom; the next frame applies it.
pub fn set_zoom_percent(view: &mut ViewContext, percent: u32) {
    let mut settings = view.settings.clone();
    settings.zoom_factor = f64::from(percent) / 100.0;
    view.actions
        .push(UiAction::SaveSettings(Box::new(settings)));
}

/// The zoom level next to `current_percent`; from 100% when it's none of the levels.
fn stepped_zoom_percent(current_percent: u32, step: isize) -> u32 {
    let current_index = ZOOM_PERCENTS
        .iter()
        .position(|percent| *percent == current_percent)
        .unwrap_or(3);
    let index = current_index
        .saturating_add_signed(step)
        .min(ZOOM_PERCENTS.len() - 1);
    ZOOM_PERCENTS[index]
}

/// Follows the saved zoom; egui's own zoom keys are off so that the setting stays the one source.
fn apply_zoom(ctx: &egui::Context, view: &ViewContext) {
    ctx.options_mut(|options| options.zoom_with_keyboard = false);
    let zoom_factor = view.settings.zoom_factor as f32;
    if (ctx.zoom_factor() - zoom_factor).abs() > f32::EPSILON {
        ctx.set_zoom_factor(zoom_factor);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_steps_through_the_levels_and_stops_at_the_ends() {
        assert_eq!(stepped_zoom_percent(100, 1), 110);
        assert_eq!(stepped_zoom_percent(100, -1), 90);
        assert_eq!(stepped_zoom_percent(150, 1), 150);
        assert_eq!(stepped_zoom_percent(70, -1), 70);
        assert_eq!(stepped_zoom_percent(125, 1), 110);
    }

    #[test]
    fn shift_shortcuts_come_before_their_plain_key() {
        for (index, (shortcut, _)) in SHORTCUTS.iter().enumerate() {
            let shadowed_by_earlier = SHORTCUTS[..index].iter().any(|(earlier, _)| {
                earlier.logical_key == shortcut.logical_key
                    && shortcut.modifiers.shift
                    && !earlier.modifiers.shift
            });
            assert!(!shadowed_by_earlier, "{shortcut:?}");
        }
    }
}
