//! A toolbar button whose icon moves while its action runs, half a round at least: push rises, pull sinks, fetch spins…

use std::f32::consts::TAU;

use egui::epaint::TextShape;
use egui::{Align2, Atom, Atoms, Button, Color32, Id, IdSalt, Response, TextStyle, Ui, Vec2, vec2};

use super::buttons::ToolbarAction;

/// How a running action's icon moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    Rise,
    Sink,
    SpinClockwise,
    SpinCounterClockwise,
    Nudge,
    Shake,
}

const PERIOD_SECONDS: f32 = 0.8;
const SPIN_PERIOD_SECONDS: f32 = 1.0;
const SHAKE_PERIOD_SECONDS: f32 = 0.3;
const TRAVEL: f32 = 3.0;

fn motion(action: ToolbarAction) -> Motion {
    match action {
        ToolbarAction::Push | ToolbarAction::Pop => Motion::Rise,
        ToolbarAction::Pull | ToolbarAction::Stash => Motion::Sink,
        ToolbarAction::Fetch | ToolbarAction::Redo | ToolbarAction::Refresh => {
            Motion::SpinClockwise
        }
        ToolbarAction::Undo => Motion::SpinCounterClockwise,
        ToolbarAction::ContinueOperation | ToolbarAction::SkipOperation => Motion::Nudge,
        ToolbarAction::AbortOperation | ToolbarAction::AbortStashApply => Motion::Shake,
    }
}

/// How long one round of `motion` takes.
fn round_seconds(motion: Motion) -> f32 {
    match motion {
        Motion::Rise | Motion::Sink | Motion::Nudge => PERIOD_SECONDS,
        Motion::SpinClockwise | Motion::SpinCounterClockwise => SPIN_PERIOD_SECONDS,
        Motion::Shake => SHAKE_PERIOD_SECONDS,
    }
}

/// Seconds into the motion of `action`'s icon, or `None` once it rests: it starts with the action and ends
/// with it, but lasts half a round at least so a short action doesn't flicker.
fn motion_seconds(ui: &Ui, action: ToolbarAction, is_running: bool) -> Option<f32> {
    let id = Id::NULL.with(("toolbar icon motion start", action));
    let now_seconds = ui.input(|input| input.time);
    let start_seconds = ui.data_mut(|data| match data.get_temp::<f64>(id) {
        Some(start_seconds) => Some(start_seconds),
        None if is_running => {
            data.insert_temp(id, now_seconds);
            Some(now_seconds)
        }
        None => None,
    })?;
    let elapsed_seconds = (now_seconds - start_seconds) as f32;
    if is_running || elapsed_seconds < round_seconds(motion(action)) / 2.0 {
        Some(elapsed_seconds)
    } else {
        ui.data_mut(|data| data.remove::<f64>(id));
        None
    }
}

/// The icon's offset and clockwise angle in radians, `time_seconds` into the motion.
fn offset_and_angle(motion: Motion, time_seconds: f32) -> (Vec2, f32) {
    // 0 → 1 → 0 once per period, easing in and out.
    let bounce = (1.0 - (time_seconds / PERIOD_SECONDS * TAU).cos()) / 2.0;
    let turn = (time_seconds / SPIN_PERIOD_SECONDS).fract() * TAU;
    match motion {
        Motion::Rise => (vec2(0.0, -TRAVEL * bounce), 0.0),
        Motion::Sink => (vec2(0.0, TRAVEL * bounce), 0.0),
        Motion::SpinClockwise => (Vec2::ZERO, turn),
        Motion::SpinCounterClockwise => (Vec2::ZERO, -turn),
        Motion::Nudge => (vec2(TRAVEL * bounce, 0.0), 0.0),
        Motion::Shake => {
            let swing = (time_seconds / SHAKE_PERIOD_SECONDS * TAU).sin();
            (vec2(TRAVEL / 2.0 * swing, 0.0), 0.0)
        }
    }
}

/// A button showing `icon` then `label` (none if empty); the icon moves while `action` is running.
pub fn button(
    ui: &mut Ui,
    action: ToolbarAction,
    icon: &str,
    label: String,
    is_running: bool,
) -> Response {
    let font_id = TextStyle::Button.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(icon.to_owned(), font_id, Color32::PLACEHOLDER);
    let icon_id = IdSalt::new("toolbar icon");
    let icon_atom = Atom::custom(icon_id, galley.size());
    let atoms = if label.is_empty() {
        Atoms::new(icon_atom)
    } else {
        Atoms::new((icon_atom, label))
    };
    let response = Button::new(atoms).atom_ui(ui);
    if let Some(rect) = response.rect(icon_id) {
        let (offset, angle) = match motion_seconds(ui, action, is_running) {
            Some(elapsed_seconds) => {
                ui.ctx().request_repaint();
                offset_and_angle(motion(action), elapsed_seconds)
            }
            None => (Vec2::ZERO, 0.0),
        };
        let color = ui.style().interact(&response.response).text_color();
        let position = rect.center() + offset - galley.size() / 2.0;
        ui.painter().add(
            TextShape::new(position, galley, color)
                .with_angle_and_anchor(angle, Align2::CENTER_CENTER),
        );
    }
    response.response
}
