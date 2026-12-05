//! The egui views: reads the core's state, returns what the user did.

pub mod fonts;
pub mod theme;
pub mod titlebar;

/// The whole window's content.
pub fn show(ui: &mut egui::Ui) {
    let palette = theme::palette(ui);
    titlebar::show(ui, "GitGud");
    egui::CentralPanel::default().show(ui, |ui| {
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() / 2.0 - 30.0);
            ui.heading(egui::RichText::new("GitGud").color(palette.primary));
            ui.label(egui::RichText::new("Nothing here yet").color(palette.text_muted));
        });
    });
    titlebar::resize_edges(ui.ctx());
}
