struct App;

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        gitgud_ui::show(ui);
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("GitGud")
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([480.0, 320.0])
            .with_decorations(false),
        ..Default::default()
    };
    eframe::run_native(
        "GitGud",
        options,
        Box::new(|cc| {
            gitgud_ui::fonts::install(&cc.egui_ctx);
            gitgud_ui::theme::apply(&cc.egui_ctx);
            Ok(Box::new(App))
        }),
    )
}
