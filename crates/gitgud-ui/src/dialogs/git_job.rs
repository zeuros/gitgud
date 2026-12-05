//! A dialog's git work of several steps on a worker thread: a spinner meanwhile, then a toast and a refresh.

use gitgud_core::repos::Refresh;

use crate::app::{UiAction, ViewContext};
use crate::loader::Loader;
use crate::toasts::Toast;

pub struct GitJob {
    loader: Loader<()>,
    running_label: String,
    success_message: String,
    failure_message: String,
}

impl GitJob {
    pub fn start(
        ctx: &egui::Context,
        running_label: impl Into<String>,
        success_message: impl Into<String>,
        failure_message: impl Into<String>,
        work: impl FnOnce() -> gitgud_git::Result<()> + Send + 'static,
    ) -> Self {
        let mut loader = Loader::default();
        loader.load(ctx, String::new(), move || {
            work().map_err(|error| error.to_string())
        });
        Self {
            loader,
            running_label: running_label.into(),
            success_message: success_message.into(),
            failure_message: failure_message.into(),
        }
    }

    /// Shows a spinner while the work runs; once it ends, toasts its outcome, refreshes and returns whether it
    /// succeeded.
    pub fn show(&mut self, ui: &mut egui::Ui, view: &mut ViewContext) -> Option<bool> {
        let Some(result) = self.loader.result() else {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(&self.running_label);
            });
            return None;
        };
        view.toasts.push(match result {
            Ok(()) => Toast::success(&self.success_message),
            Err(error) => Toast::error(&self.failure_message).with_detail(error),
        });
        view.actions.push(UiAction::Refresh(Refresh::All));
        Some(result.is_ok())
    }
}

/// A button filled with `fill`, for a dialog's main or dangerous choice.
pub fn filled_button(ui: &egui::Ui, text: &str, fill: egui::Color32) -> egui::Button<'static> {
    let palette = crate::theme::palette(ui);
    egui::Button::new(egui::RichText::new(text).color(palette.primary_text)).fill(fill)
}
