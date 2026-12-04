//! The egui views: reads the core's state, returns what the user did.

/// The whole window's content.
pub fn show(ui: &mut egui::Ui) {
    ui.centered_and_justified(|ui| ui.heading("GitGud"));
}
