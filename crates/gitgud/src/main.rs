//! The binary: git's credential helper or sequence editor when git runs it as one, else the app's window.

struct App(gitgud_ui::app::App);

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.show(ui);
    }
}

use gitgud_git::{credential, sequence_editor};

fn main() -> eframe::Result {
    // Git runs this binary as its credential helper and sequence editor.
    if let Some(exit_code) =
        credential::run_if_requested().or_else(sequence_editor::run_if_requested)
    {
        std::process::exit(exit_code);
    }
    sequence_editor::expose_binary_name();
    credential::configure_git();

    let options = eframe::NativeOptions {
        viewport: gitgud_ui::app::restore_window(
            egui::ViewportBuilder::default()
                .with_title("GitGud")
                .with_inner_size([1280.0, 720.0])
                .with_min_inner_size([480.0, 320.0])
                .with_decorations(false),
        ),
        wgpu_options: wgpu_options(),
        ..Default::default()
    };
    eframe::run_native(
        "GitGud",
        options,
        Box::new(|cc| {
            gitgud_ui::fonts::install(&cc.egui_ctx);
            Ok(Box::new(App(gitgud_ui::app::App::new(&cc.egui_ctx))))
        }),
    )
}

/// No vsync on NVIDIA under Wayland: there FIFO blocks frame acquire forever while the window is hidden.
fn wgpu_options() -> eframe::egui_wgpu::WgpuConfiguration {
    let mut options = eframe::egui_wgpu::WgpuConfiguration::default();
    let on_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    let on_nvidia = std::path::Path::new("/proc/driver/nvidia").exists();
    if on_wayland && on_nvidia {
        options.surface.present_mode = eframe::egui_wgpu::wgpu::PresentMode::AutoNoVsync;
    }
    options
}
