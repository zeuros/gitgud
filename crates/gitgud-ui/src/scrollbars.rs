//! Scroll areas with the theme's scrollbar colors, as 2.x's: a tinted thumb, the primary color under the pointer.

use std::ops::Range;
use std::sync::Arc;

use egui::scroll_area::ScrollAreaOutput;
use egui::{ScrollArea, Style, Ui};

use crate::theme;

/// `area.show` with the theme's scrollbar.
pub fn show<R>(
    ui: &mut Ui,
    area: ScrollArea,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> ScrollAreaOutput<R> {
    themed(ui, |ui, content_style| {
        area.show(ui, |ui| {
            ui.set_style(content_style);
            add_contents(ui)
        })
    })
}

/// `area.show_rows` with the theme's scrollbar.
pub fn show_rows<R>(
    ui: &mut Ui,
    area: ScrollArea,
    row_height: f32,
    row_count: usize,
    add_contents: impl FnOnce(&mut Ui, Range<usize>) -> R,
) -> ScrollAreaOutput<R> {
    themed(ui, |ui, content_style| {
        area.show_rows(ui, row_height, row_count, |ui, rows| {
            ui.set_style(content_style);
            add_contents(ui, rows)
        })
    })
}

/// Runs `show` with egui's handle colors, the widgets' fills, set to the thumb's; its content gets the style back.
fn themed<R>(ui: &mut Ui, show: impl FnOnce(&mut Ui, Arc<Style>) -> R) -> R {
    let content_style = ui.style().clone();
    let palette = theme::palette(ui);
    let style = ui.style_mut();
    style.spacing.scroll.foreground_color = false;
    style.spacing.scroll.active_handle_opacity = 1.0;
    let widgets = &mut style.visuals.widgets;
    widgets.inactive.bg_fill = palette.scrollbar_thumb;
    widgets.hovered.bg_fill = palette.scrollbar_thumb_hover;
    widgets.active.bg_fill = palette.scrollbar_thumb_hover;
    let output = show(ui, Arc::clone(&content_style));
    ui.set_style(content_style);
    output
}
