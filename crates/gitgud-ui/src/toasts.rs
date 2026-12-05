//! Short messages in the window's corner: what failed or happened in the background.

use egui::{Align, Align2, Color32, CornerRadius, Id, Layout, Order, RichText, Stroke, vec2};

use crate::{fonts, theme};

/// How long a toast stays, the pointer off the stack.
pub const LIFETIME_SECONDS: f64 = 5.0;
/// An error with a detail takes longer to read.
pub const ERROR_DETAIL_LIFETIME_SECONDS: f64 = 10.0;
const WIDTH: f32 = 360.0;
const MARGIN: f32 = 16.0;
const DETAIL_MAX_HEIGHT: f32 = 200.0;

const INFO_ICON: &str = "\u{f05a}";
const SUCCESS_ICON: &str = "\u{f058}";
const WARNING_ICON: &str = "\u{f071}";
const ERROR_ICON: &str = "\u{f057}";
const CARET_RIGHT: &str = "\u{f0da}";
const CARET_DOWN: &str = "\u{f0d7}";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    pub kind: ToastKind,
    pub summary: String,
    pub detail: Option<String>,
    /// Stays until closed.
    pub is_sticky: bool,
}

impl Toast {
    pub fn new(kind: ToastKind, summary: impl Into<String>) -> Self {
        Self {
            kind,
            summary: summary.into(),
            detail: None,
            is_sticky: false,
        }
    }

    pub fn info(summary: impl Into<String>) -> Self {
        Self::new(ToastKind::Info, summary)
    }

    pub fn success(summary: impl Into<String>) -> Self {
        Self::new(ToastKind::Success, summary)
    }

    pub fn warning(summary: impl Into<String>) -> Self {
        Self::new(ToastKind::Warning, summary)
    }

    pub fn error(summary: impl Into<String>) -> Self {
        Self::new(ToastKind::Error, summary)
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub fn sticky(mut self) -> Self {
        self.is_sticky = true;
        self
    }
}

struct ShownToast {
    id: u64,
    toast: Toast,
    remaining_seconds: f64,
    is_detail_open: bool,
}

/// The toasts shown.
#[derive(Default)]
pub struct Toasts {
    toasts: Vec<ShownToast>,
    next_id: u64,
    /// `input.time` of the last frame drawn.
    last_time: Option<f64>,
}

fn lifetime_seconds(toast: &Toast) -> f64 {
    if toast.kind == ToastKind::Error && toast.detail.is_some() {
        ERROR_DETAIL_LIFETIME_SECONDS
    } else {
        LIFETIME_SECONDS
    }
}

impl Toasts {
    /// Shows `toast`; one already shown with the same text restarts its timeout instead.
    pub fn push(&mut self, toast: Toast) {
        if let Some(shown) = self.toasts.iter_mut().find(|shown| shown.toast == toast) {
            shown.remaining_seconds = lifetime_seconds(&toast);
            return;
        }
        self.next_id += 1;
        self.toasts.push(ShownToast {
            id: self.next_id,
            remaining_seconds: lifetime_seconds(&toast),
            toast,
            is_detail_open: false,
        });
    }

    /// Counts `elapsed_seconds` down on the toasts that aren't sticky, removing the expired ones.
    fn advance(&mut self, elapsed_seconds: f64) {
        for shown in &mut self.toasts {
            if !shown.toast.is_sticky {
                shown.remaining_seconds -= elapsed_seconds;
            }
        }
        self.toasts.retain(|shown| shown.remaining_seconds > 0.0);
    }

    fn close(&mut self, id: u64) {
        self.toasts.retain(|shown| shown.id != id);
    }

    /// Draws the toasts over the window, in its bottom-right corner; the pointer over them stops their timeouts.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let time = ctx.input(|input| input.time);
        let elapsed_seconds = self.last_time.map_or(0.0, |last_time| time - last_time);
        self.last_time = Some(time);
        if self.toasts.is_empty() {
            return;
        }

        let palette = theme::palette(ui);
        let mut closed_id = None;
        let area = egui::Area::new(Id::NULL.with("toasts"))
            .order(Order::Foreground)
            .anchor(Align2::RIGHT_BOTTOM, vec2(-MARGIN, -MARGIN))
            .show(&ctx, |ui| {
                ui.set_width(WIDTH);
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    for shown in &mut self.toasts {
                        if toast_card(ui, palette, shown) {
                            closed_id = Some(shown.id);
                        }
                    }
                });
            });
        let is_hovered = ctx
            .pointer_hover_pos()
            .is_some_and(|pointer| area.response.rect.contains(pointer));

        if let Some(id) = closed_id {
            self.close(id);
        }
        if !is_hovered {
            self.advance(elapsed_seconds);
        }
        let next_expiry = self
            .toasts
            .iter()
            .filter(|shown| !shown.toast.is_sticky)
            .map(|shown| shown.remaining_seconds)
            .reduce(f64::min);
        if let Some(seconds) = next_expiry {
            ctx.request_repaint_after_secs(seconds.max(0.0) as f32);
        }
    }
}

fn kind_style(kind: ToastKind, palette: &theme::Palette) -> (&'static str, Color32) {
    match kind {
        ToastKind::Info => (INFO_ICON, palette.primary),
        ToastKind::Success => (SUCCESS_ICON, palette.success),
        ToastKind::Warning => (WARNING_ICON, palette.warning),
        ToastKind::Error => (ERROR_ICON, palette.danger),
    }
}

/// One toast; returns whether its close button was clicked.
fn toast_card(ui: &mut egui::Ui, palette: &theme::Palette, shown: &mut ShownToast) -> bool {
    let (icon, color) = kind_style(shown.toast.kind, palette);
    let mut is_closed = false;
    let frame = egui::Frame::new()
        .fill(palette.surface)
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.6)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::symmetric(12, 10))
        .shadow(ui.visuals().popup_shadow);
    let response = frame.show(ui, |ui| {
        ui.set_width(WIDTH - 24.0);
        ui.horizontal_top(|ui| {
            ui.label(RichText::new(icon).color(color).size(16.0));
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                let close = ui
                    .add(egui::Button::new(RichText::new(fonts::CLOSE).size(11.0)).frame(false))
                    .on_hover_text("Close");
                is_closed = close.clicked();
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(&shown.toast.summary).color(palette.text_strong),
                        )
                        .wrap(),
                    );
                });
            });
        });
        if let Some(detail) = &shown.toast.detail {
            let caret = if shown.is_detail_open {
                CARET_DOWN
            } else {
                CARET_RIGHT
            };
            let toggle = ui.add(
                egui::Button::new(
                    RichText::new(format!("{caret} Details"))
                        .small()
                        .color(palette.text_muted),
                )
                .frame(false),
            );
            if toggle.clicked() {
                shown.is_detail_open = !shown.is_detail_open;
            }
            if shown.is_detail_open {
                egui::ScrollArea::vertical()
                    .id_salt(("toast_detail", shown.id))
                    .max_height(DETAIL_MAX_HEIGHT)
                    .show(ui, |ui| {
                        ui.add(
                            egui::Label::new(RichText::new(detail).monospace())
                                .wrap()
                                .selectable(true),
                        );
                    });
            }
        }
    });
    // A colored bar along the left edge.
    let rect = response.response.rect;
    ui.painter().rect_filled(
        egui::Rect::from_min_size(rect.min, vec2(4.0, rect.height())),
        CornerRadius {
            nw: 8,
            sw: 8,
            ne: 0,
            se: 0,
        },
        color,
    );
    is_closed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toasts_expire_after_their_lifetime() {
        let mut toasts = Toasts::default();
        toasts.push(Toast::info("fetched"));
        toasts.advance(LIFETIME_SECONDS - 1.0);
        assert_eq!(toasts.toasts.len(), 1);
        toasts.advance(1.0);
        assert!(toasts.toasts.is_empty());
    }

    #[test]
    fn sticky_toasts_stay() {
        let mut toasts = Toasts::default();
        toasts.push(Toast::warning("watch limit reached").sticky());
        toasts.advance(LIFETIME_SECONDS * 10.0);
        assert_eq!(toasts.toasts.len(), 1);
    }

    #[test]
    fn pushing_a_shown_toast_restarts_its_timeout() {
        let mut toasts = Toasts::default();
        toasts.push(Toast::error("git push failed").with_detail("rejected"));
        toasts.advance(LIFETIME_SECONDS - 1.0);
        toasts.push(Toast::error("git push failed").with_detail("rejected"));
        toasts.advance(LIFETIME_SECONDS - 1.0);
        assert_eq!(toasts.toasts.len(), 1);
    }

    #[test]
    fn closing_removes_only_that_toast() {
        let mut toasts = Toasts::default();
        toasts.push(Toast::info("one"));
        toasts.push(Toast::info("two"));
        let first_id = toasts.toasts[0].id;
        toasts.close(first_id);
        let summaries: Vec<&str> = toasts
            .toasts
            .iter()
            .map(|shown| shown.toast.summary.as_str())
            .collect();
        assert_eq!(summaries, ["two"]);
    }
}
