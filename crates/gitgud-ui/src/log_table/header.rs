//! The column titles and the handles that resize the columns.

use super::*;

/// The column titles, with a handle on each edge to drag it.
pub(super) fn show_header(
    ui: &mut egui::Ui,
    state: &mut LogTable,
    widths: &[f32],
    table_id: Id,
    palette: &Palette,
) {
    let (header_rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), HEADER_HEIGHT), Sense::hover());
    let painter = ui.painter().with_clip_rect(header_rect);
    let mut left = header_rect.left();
    for (index, (column, &width)) in COLUMNS.iter().zip(widths).enumerate() {
        let cell = Rect::from_x_y_ranges(left..=left + width, header_rect.y_range());
        cell_text(
            &painter,
            cell,
            column.title(),
            FontId::proportional(12.0),
            palette.text_muted,
        );
        left += width;
        if !columns::is_resizable_edge(index) {
            continue;
        }

        let handle_rect = Rect::from_center_size(
            pos2(left, header_rect.center().y),
            vec2(RESIZE_HANDLE_WIDTH, HEADER_HEIGHT),
        );
        let handle = ui.interact(
            handle_rect,
            table_id.with(("resize_column", index)),
            Sense::drag(),
        );
        let active = handle.hovered() || handle.dragged();
        if active {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
        let line_color = if active {
            palette.primary
        } else {
            palette.separator
        };
        painter.vline(
            left,
            header_rect.y_range().shrink(6.0),
            Stroke::new(1.0, line_color),
        );
        if handle.drag_started() {
            state.column_resize = Some(ColumnResize {
                column: index,
                start_widths: widths.to_vec(),
                dx: 0.0,
            });
        }
        if handle.dragged()
            && let Some(resize) = &mut state.column_resize
        {
            resize.dx += handle.drag_delta().x;
        }
        if handle.drag_stopped() && state.column_resize.take().is_some() {
            state.column_shares = columns::shares_of(widths);
        }
    }
    painter.hline(
        header_rect.x_range(),
        header_rect.bottom() - 0.5,
        Stroke::new(1.0, palette.separator),
    );
}
