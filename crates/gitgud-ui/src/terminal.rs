//! A PTY session's screen: draws its grid, sends keys and the size back.

use gitgud_core::pty::{PtyId, PtySessions};

/// What a view keeps between frames: scrolling, selection.
#[derive(Default)]
pub struct TerminalView {}

/// Fills the available space with the session's screen.
pub fn show(
    ui: &mut egui::Ui,
    _state: &mut TerminalView,
    _sessions: &PtySessions,
    _id: PtyId,
) -> egui::Response {
    ui.allocate_response(ui.available_size(), egui::Sense::click())
}
