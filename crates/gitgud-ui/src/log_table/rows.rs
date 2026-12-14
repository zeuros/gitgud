//! The rows: their cells, chips and the graph, virtualized by the scroll area.

use super::*;

fn format_date(seconds: i64, time_zone: &TimeZone) -> String {
    Timestamp::from_second(seconds)
        .map(|timestamp| {
            timestamp
                .to_zoned_datetime(time_zone.clone())
                .strftime(DATE_FORMAT)
                .to_string()
        })
        .unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
fn show_row_cells(
    painter: &Painter,
    repo: &Repo,
    row: usize,
    rect: Rect,
    cell: &dyn Fn(Rect, Column) -> Rect,
    time_zone: &TimeZone,
    palette: &Palette,
    fade: &dyn Fn(Color32) -> Color32,
) {
    let body = FontId::proportional(theme::BODY_SIZE);
    let Some(commit) = commit_at_row(&repo.data().logs, first_commit_row(repo), row) else {
        cell_text(
            painter,
            cell(rect, Column::Message),
            "WIP",
            body,
            fade(palette.text),
        );
        return;
    };
    cell_text(
        painter,
        cell(rect, Column::Message),
        row_message(repo, commit),
        body.clone(),
        fade(palette.text),
    );
    cell_text(
        painter,
        cell(rect, Column::Author),
        &commit.author.name,
        body,
        fade(palette.text_muted),
    );
    cell_text(
        painter,
        cell(rect, Column::Date),
        &format_date(commit.author.date_seconds, time_zone),
        FontId::proportional(13.0),
        fade(palette.text_muted),
    );
    cell_text(
        painter,
        cell(rect, Column::Sha),
        &commit.short_sha,
        FontId::monospace(12.0),
        fade(palette.text_muted),
    );
}

/// A clicked row and the modifiers held.
pub(super) type RowClick = (usize, SelectModifiers);

/// Draws the visible rows and the graph; returns the scroll area's output with the row clicked, if any.
pub(super) fn show_rows(
    ui: &mut egui::Ui,
    state: &mut LogTable,
    repo: &Repo,
    widths: &[f32],
    table_id: Id,
    view: &mut ViewContext,
) -> ScrollAreaOutput<Option<RowClick>> {
    let palette = theme::palette(ui);
    let commits = &repo.data().logs;
    let first_commit_row = first_commit_row(repo);
    let row_count = commits.len() + first_commit_row;
    let layout = repo.log_graph(first_commit_row == 1);
    let selected_shas = selected_shas(repo);
    let search = state.search_bar.as_ref().map(|bar| &bar.search);
    let time_zone = TimeZone::system();
    let mut scroll_area = ScrollArea::vertical()
        .id_salt(table_id.with("rows"))
        .auto_shrink(false);
    if let Some(offset) = state.scroll_request.take() {
        scroll_area = scroll_area.vertical_scroll_offset(offset);
    }
    let reveal_row = state.reveal_row.take();

    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        crate::scrollbars::show_rows(ui, scroll_area, ROW_HEIGHT, row_count, |ui, rows| {
            let log_top = ui.max_rect().top() - rows.start as f32 * ROW_HEIGHT;
            let left = ui.max_rect().left();
            let row_width = widths.iter().sum::<f32>().max(ui.available_width());
            let mut column_left = left;
            let column_x: Vec<(f32, f32)> = widths
                .iter()
                .map(|&width| {
                    let x = (column_left, column_left + width);
                    column_left += width;
                    x
                })
                .collect();
            let rows_look = RowsLook {
                repo,
                palette,
                selected_shas: &selected_shas,
                search,
                time_zone: &time_zone,
                layout,
                column_x: &column_x,
                row_width,
            };
            if let Some(row) = reveal_row {
                let top = log_top + row as f32 * ROW_HEIGHT;
                let row_rect = Rect::from_x_y_ranges(left..=left + 1.0, top..=top + ROW_HEIGHT);
                ui.scroll_to_rect(row_rect, Some(egui::Align::Center));
            }
            let mut clicked = None;
            for row in rows.clone() {
                clicked = show_row(ui, &rows_look, row, view).or(clicked);
            }

            let (graph_left, graph_right) = column_x[1];
            let graph_rect =
                Rect::from_x_y_ranges(graph_left..=graph_right, ui.clip_rect().y_range());
            let graph_painter = ui
                .painter()
                .with_clip_rect(graph_rect.intersect(ui.clip_rect()));
            graph::draw(
                &graph_painter,
                pos2(graph_left, log_top),
                layout,
                rows,
                repo,
                palette,
            );
            clicked
        })
    })
    .inner
}

/// What every visible row is drawn with.
struct RowsLook<'a> {
    repo: &'a Repo,
    palette: &'static Palette,
    selected_shas: &'a HashSet<&'a str>,
    search: Option<&'a LogSearch>,
    time_zone: &'a TimeZone,
    layout: &'a GraphLayout,
    /// Each column's left and right edges.
    column_x: &'a [(f32, f32)],
    row_width: f32,
}

impl RowsLook<'_> {
    fn cell(&self, rect: Rect, column: Column) -> Rect {
        let (left, right) = self.column_x[COLUMNS.iter().position(|&c| c == column).unwrap_or(0)];
        Rect::from_x_y_ranges(left..=right, rect.y_range())
    }
}

/// One row: background, cells, chips, menu and drag and drop; returns the click on it.
fn show_row(
    ui: &mut egui::Ui,
    look: &RowsLook,
    row: usize,
    view: &mut ViewContext,
) -> Option<RowClick> {
    let RowsLook { repo, palette, .. } = *look;
    let sha = row_sha(repo, row);
    let row_chips = if sha == INDEX_ROW_SHA {
        Vec::new()
    } else {
        chips::chips_at(repo, sha)
    };
    let sense = if row_chips
        .iter()
        .any(|chip| chips::drag_item(chip).is_some())
    {
        Sense::click_and_drag()
    } else {
        Sense::click()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(look.row_width, ROW_HEIGHT), sense);
    // The row's name and selection for screen readers and the e2e scenarios.
    response.widget_info(|| {
        let name = commit_at_row(&repo.data().logs, first_commit_row(repo), row)
            .map_or("WIP", |commit| row_message(repo, commit));
        let is_selected = look.selected_shas.contains(sha);
        egui::WidgetInfo::selected(egui::Role::Button, true, is_selected, name)
    });
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let lane = look
        .layout
        .rows
        .get(row)
        .map_or(0, |graph_row| graph_row.lane);
    // From the commit's node rightwards, as in 2.x.
    let highlight_left = look.cell(rect, Column::Graph).left() + graph::lane_x(lane);
    // The node's outer edge: its ring's stroke straddles the radius.
    let highlight_half_height = graph::NODE_RADIUS + graph::EDGE_WIDTH / 2.0;
    let highlight_y_range =
        rect.center().y - highlight_half_height..=rect.center().y + highlight_half_height;
    let highlight = Rect::from_x_y_ranges(highlight_left..=rect.right(), highlight_y_range);
    let stack_id = ui.make_persistent_id(("chips_stack", sha));
    let stack_rect: Option<Rect> = ui.data(|data| data.get_temp(stack_id)).flatten();
    let pointer_in_own_stack = stack_rect.is_some_and(|stack| {
        ui.input(|input| input.pointer.hover_pos())
            .is_some_and(|pos| stack.contains(pos))
    });
    let stack_owner_id = ui.make_persistent_id("chips_stack_owner");
    let frame = ui.ctx().cumulative_pass_nr();
    if pointer_in_own_stack {
        ui.data_mut(|data| data.insert_temp(stack_owner_id, (frame, sha.to_owned())));
    }
    // A stack spilling over this row owns the pointer: only its own row is hovered.
    let stack_owner: Option<(u64, String)> = ui.data(|data| data.get_temp(stack_owner_id));
    let other_row_owns_pointer =
        stack_owner.is_some_and(|(owner_frame, owner)| owner_frame + 1 >= frame && owner != sha);
    if look.selected_shas.contains(sha) {
        painter.rect_filled(highlight, 0.0, palette.row_selected);
    } else if pointer_in_own_stack || (response.hovered() && !other_row_owns_pointer) {
        painter.rect_filled(highlight, 0.0, palette.row_hover);
    }
    let dimmed = look.search.is_some_and(|search| search.is_dimmed(row));
    let fade = |color: Color32| {
        if dimmed {
            color.gamma_multiply(DIMMED_ALPHA)
        } else {
            color
        }
    };
    let cell = |rect: Rect, column: Column| look.cell(rect, column);
    show_row_cells(
        &painter,
        repo,
        row,
        rect,
        &cell,
        look.time_zone,
        palette,
        &fade,
    );

    let chips_cell = look.cell(rect, Column::Chips);
    // The stack spills over the rows below, which then own the hover: follow the pointer into last frame's stack too.
    // It folds while a menu is open, as it is drawn above menus, and under another row's stack, not to be drawn over it.
    let chips_hovered = !egui::Popup::is_any_open(ui.ctx())
        && !other_row_owns_pointer
        && ui
            .input(|input| input.pointer.hover_pos())
            .is_some_and(|pos| {
                chips_cell.contains(pos) || stack_rect.is_some_and(|stack| stack.contains(pos))
            });
    let drop_highlight = crate::drag_drop::log_row_highlight(ui, &response, repo, sha);
    let chip_rects = chips::draw(
        ui,
        stack_id,
        chips_cell,
        &row_chips,
        repo,
        (lane, palette),
        chips_hovered,
        drop_highlight,
    );
    let stack = chip_rects
        .iter()
        .fold(Rect::NOTHING, |all, rect| all.union(*rect));
    let is_stack_shown = chips_hovered && chip_rects.len() > 1;
    ui.data_mut(|data| data.insert_temp(stack_id, is_stack_shown.then_some(stack)));
    // Not while dragging, so that the rows under a stack stay drop targets.
    let chip_responses = if is_stack_shown && !egui::DragAndDrop::has_any_payload(ui.ctx()) {
        chips::interact_stack(ui, stack_id, &chip_rects)
    } else {
        Vec::new()
    };
    let chip_event = |pointer: Option<egui::Pos2>, happened: fn(&egui::Response) -> bool| {
        pressed_chip(&response, &chip_responses, &chip_rects, pointer, happened)
    };
    let pointer = response.interact_pointer_pos();
    if let Some((_, Some(index))) = chip_event(pointer, egui::Response::double_clicked) {
        double_click_chip(row_chips.get(index), repo, view);
    }
    let press_origin = ui.input(|input| input.pointer.press_origin());
    if let Some((chip_response, index)) = chip_event(press_origin, egui::Response::drag_started) {
        // Dragged off its chips, a row drags its first draggable one.
        let item = match index {
            Some(index) => row_chips.get(index).and_then(chips::drag_item),
            None => row_chips.iter().find_map(chips::drag_item),
        };
        if let Some(item) = item {
            chip_response.dnd_set_drag_payload(item);
        }
    }
    let right_clicked = chip_event(pointer, egui::Response::secondary_clicked);
    row_menu(ui, &response, right_clicked, &row_chips, repo, sha, view);
    crate::drag_drop::log_row(
        ui,
        &response,
        drop_highlight,
        !row_chips.is_empty(),
        repo,
        sha,
        view,
    );
    chip_event(pointer, egui::Response::clicked)?;
    let modifiers = ui.input(|input| input.modifiers);
    Some((
        row,
        SelectModifiers {
            ctrl: modifiers.command,
            shift: modifiers.shift,
        },
    ))
}

/// The response a pointer event `happened` on, a stacked chip's or else the row's, and the chip it is on: the stacked
/// chip itself, or the row's chip at `pointer`.
fn pressed_chip<'a>(
    row_response: &'a egui::Response,
    chip_responses: &'a [egui::Response],
    chip_rects: &[Rect],
    pointer: Option<egui::Pos2>,
    happened: fn(&egui::Response) -> bool,
) -> Option<(&'a egui::Response, Option<usize>)> {
    if let Some(index) = chip_responses.iter().position(happened) {
        return Some((&chip_responses[index], Some(index)));
    }
    happened(row_response).then(|| {
        let index = pointer.and_then(|pointer| chips::chip_index_at(chip_rects, pointer));
        (row_response, index)
    })
}

/// The menu of the chip right clicked, a branch's or a tag's, else the commit's; kept while it stays open.
fn row_menu(
    ui: &egui::Ui,
    response: &egui::Response,
    right_clicked: Option<(&egui::Response, Option<usize>)>,
    row_chips: &[chips::Chip],
    repo: &Repo,
    sha: &str,
    view: &mut ViewContext,
) {
    let clicked_chip_id = response.id.with("right clicked chip");
    let is_first_selected = repo.selected_commit_shas.first().map(String::as_str) == Some(sha);
    // A stacked chip's right click opens the row's menu, which stays open once the stack folds.
    let mut menu_response = response.clone();
    if is_first_selected && super::keyboard_menu::open_if_requested(ui, response) {
        ui.data_mut(|data| data.insert_temp(clicked_chip_id, None::<usize>));
    } else if let Some((clicked_response, chip_index)) = right_clicked {
        menu_response = clicked_response.clone();
        menu_response.id = response.id;
        ui.data_mut(|data| data.insert_temp(clicked_chip_id, chip_index));
    }
    let chip_index = ui.data(|data| data.get_temp::<Option<usize>>(clicked_chip_id));
    match chip_index.flatten().and_then(|index| row_chips.get(index)) {
        Some(chips::Chip::Branch(pair)) => {
            if let Some(branch) = pair.local_branch.or(pair.remote_branch) {
                crate::left_panel::menus::branch_menu(&menu_response, branch, view);
            }
        }
        Some(chips::Chip::Tag(tag)) => {
            crate::left_panel::menus::tag_menu(&menu_response, tag, view);
        }
        _ => menu::commit_menu(&menu_response, repo, sha, view),
    }
}

/// A double click on a branch chip checks the branch out, or switches to the worktree holding it.
fn double_click_chip(chip: Option<&chips::Chip>, repo: &Repo, view: &mut ViewContext) {
    if let Some(chips::Chip::Branch(pair)) = chip
        && let Some(branch) = pair.local_branch.or(pair.remote_branch)
    {
        crate::left_panel::checkout_branch(view, repo, branch, |_| None);
    }
}
