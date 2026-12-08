//! The sections stacked in the panel's height, as in 2.x: each has its header and its own scrollbar, and shares
//! the height left by the collapsed and empty ones. Dragging the line between two expanded sections moves it.

use super::*;

const MIN_SECTION_HEIGHT: f32 = ROW_HEIGHT * 2.0;
const SPLITTER_GRAB_HEIGHT: f32 = 6.0;

/// The sections' heights and scroll positions, kept between frames.
pub(super) struct Sections {
    /// Each section's share of the expanded sections' height, in [`Section::ALL`]'s order.
    pub(super) shares: [f32; Section::ALL.len()],
    scroll: HashMap<Section, SectionScroll>,
    /// The rows' range, from the section's top, to scroll into view.
    scroll_target: Option<(Section, f32, f32)>,
}

#[derive(Clone, Copy, Default)]
struct SectionScroll {
    offset: f32,
    viewport_height: f32,
}

impl Default for Sections {
    fn default() -> Self {
        Self {
            shares: [1.0; Section::ALL.len()],
            scroll: HashMap::new(),
            scroll_target: None,
        }
    }
}

impl Sections {
    /// Scrolls the section holding `key` to show its row.
    pub(super) fn scroll_to(&mut self, tree: &[Node], collapsed_keys: &HashSet<String>, key: &str) {
        for node in tree {
            let Item::Section(section) = node.item else {
                continue;
            };
            let rows = tree::visible_rows(&node.children, collapsed_keys);
            if let Some(index) = rows.iter().position(|row| row.node.key == key) {
                let top = index as f32 * ROW_HEIGHT;
                self.scroll_target = Some((section, top, top + ROW_HEIGHT));
            }
        }
    }

    /// The height of the section holding `key`'s rows, for Page Up / Page Down.
    pub(super) fn viewport_height_of(&self, tree: &[Node], key: Option<&str>) -> f32 {
        let section = key.and_then(|key| {
            tree.iter()
                .find(|node| node.key == key || contains_key(&node.children, key))
        });
        let section = match section.map(|node| &node.item) {
            Some(Item::Section(section)) => *section,
            _ => return ROW_HEIGHT * 10.0,
        };
        self.scroll
            .get(&section)
            .map_or(ROW_HEIGHT * 10.0, |scroll| scroll.viewport_height)
    }

    fn share(&self, section: Section) -> f32 {
        self.shares[section_index(section)]
    }
}

fn section_index(section: Section) -> usize {
    Section::ALL
        .iter()
        .position(|other| *other == section)
        .unwrap_or_default()
}

fn contains_key(nodes: &[Node], key: &str) -> bool {
    nodes
        .iter()
        .any(|node| node.key == key || contains_key(&node.children, key))
}

/// Draws the sections; returns the row clicked and how.
pub(super) fn show(
    ui: &mut Ui,
    tree: &[Node],
    sections: &mut Sections,
    context: &RowContext,
    view: &mut ViewContext,
) -> Option<(Interaction, String)> {
    let expanded: Vec<Section> = tree
        .iter()
        // An empty section's header says so: it needs no body.
        .filter(|node| !node.children.is_empty() && !context.collapsed_keys.contains(&node.key))
        .filter_map(|node| match node.item {
            Item::Section(section) => Some(section),
            _ => None,
        })
        .collect();
    let bodies_height = (ui.available_height() - tree.len() as f32 * ROW_HEIGHT).max(0.0);
    let shares_sum: f32 = expanded
        .iter()
        .map(|section| sections.share(*section))
        .sum();
    let scroll_target = sections.scroll_target.take();
    let mut clicked = None;
    let mut splitter_drags = Vec::new();

    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for node in tree {
            let header = Row { node, depth: 0 };
            if let Some(interaction) = show_row(ui, header, context, view) {
                clicked = Some((interaction, node.key.clone()));
            }
            let Item::Section(section) = node.item else {
                continue;
            };
            if !expanded.contains(&section) {
                continue;
            }
            let height = bodies_height * sections.share(section) / shares_sum.max(f32::EPSILON);
            let mut scroll_area = egui::ScrollArea::vertical()
                .id_salt(("left_panel_section", node.key.as_str()))
                .auto_shrink(false)
                .min_scrolled_height(height)
                .max_height(height);
            let scroll = sections.scroll.entry(section).or_default();
            if let Some((target_section, top, bottom)) = scroll_target
                && target_section == section
            {
                if top < scroll.offset {
                    scroll_area = scroll_area.vertical_scroll_offset(top);
                } else if bottom > scroll.offset + scroll.viewport_height {
                    scroll_area =
                        scroll_area.vertical_scroll_offset(bottom - scroll.viewport_height);
                }
            }
            let rows: Vec<Row> = tree::visible_rows(&node.children, context.collapsed_keys)
                .into_iter()
                .map(|row| Row {
                    depth: row.depth + 1,
                    ..row
                })
                .collect();
            let output = crate::scrollbars::show_rows(
                ui,
                scroll_area,
                ROW_HEIGHT,
                rows.len(),
                |ui, range| {
                    let mut clicked = None;
                    for row in &rows[range] {
                        if let Some(interaction) = show_row(ui, *row, context, view) {
                            clicked = Some((interaction, row.node.key.clone()));
                        }
                    }
                    clicked
                },
            );
            *scroll = SectionScroll {
                offset: output.state.clamped_offset().y,
                viewport_height: output.inner_rect.height(),
            };
            if output.inner.is_some() {
                clicked = output.inner;
            }

            let is_last_expanded = expanded.last() == Some(&section);
            if !is_last_expanded {
                let bottom = output.inner_rect.bottom();
                if let Some(drag) = splitter(ui, node, bottom, context.palette) {
                    splitter_drags.push((section, drag));
                }
            }
        }
    });

    for (section, drag) in splitter_drags {
        resize(
            sections,
            &expanded,
            section,
            drag,
            bodies_height,
            shares_sum,
        );
    }
    clicked
}

/// One row with its menu and drag and drop; the interaction its click made.
fn show_row(
    ui: &mut Ui,
    row: Row,
    context: &RowContext,
    view: &mut ViewContext,
) -> Option<Interaction> {
    let response = draw_row(ui, row, context);
    if row.node.item == Item::Section(Section::Agents) {
        new_agent_button(ui, &response, context.palette, view);
    }
    menus::row_menu(&response, row.node, view);
    crate::drag_drop::left_panel_row(ui, &response, row.node, view);
    row_interaction(&response, row)
}

/// The line under a section, dragged to resize it; its drag this frame.
fn splitter(ui: &Ui, node: &Node, y: f32, palette: &Palette) -> Option<f32> {
    let width_range = ui.max_rect().x_range();
    let rect = egui::Rect::from_x_y_ranges(
        width_range,
        (y - SPLITTER_GRAB_HEIGHT / 2.0)..=(y + SPLITTER_GRAB_HEIGHT / 2.0),
    );
    let response = ui.interact(
        rect,
        ui.scope_id().with(("section_splitter", node.key.as_str())),
        Sense::drag(),
    );
    let active = response.hovered() || response.dragged();
    if active {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    let color = if active {
        palette.primary
    } else {
        palette.separator
    };
    ui.painter().hline(width_range, y, Stroke::new(1.0, color));
    response.dragged().then(|| response.drag_delta().y)
}

/// Moves `drag` pixels from the expanded section after `section` to `section` (or back), keeping both above the
/// minimum height.
fn resize(
    sections: &mut Sections,
    expanded: &[Section],
    section: Section,
    drag: f32,
    bodies_height: f32,
    shares_sum: f32,
) {
    let Some(position) = expanded.iter().position(|other| *other == section) else {
        return;
    };
    let Some(&next) = expanded.get(position + 1) else {
        return;
    };
    if bodies_height <= 0.0 {
        return;
    }
    let pixels_per_share = bodies_height / shares_sum;
    let height = sections.share(section) * pixels_per_share;
    let next_height = sections.share(next) * pixels_per_share;
    let (min_drag, max_drag) = (
        MIN_SECTION_HEIGHT - height,
        next_height - MIN_SECTION_HEIGHT,
    );
    if min_drag > max_drag {
        return;
    }
    let drag = drag.clamp(min_drag, max_drag);
    sections.shares[section_index(section)] = (height + drag) / pixels_per_share;
    sections.shares[section_index(next)] = (next_height - drag) / pixels_per_share;
}

fn row_interaction(response: &egui::Response, row: Row) -> Option<Interaction> {
    let on_caret = row.node.is_expandable()
        && response
            .interact_pointer_pos()
            .is_some_and(|pointer| pointer.x < response.rect.left() + caret_right(row.depth));
    if response.clicked() && on_caret {
        Some(Interaction::Toggle)
    } else if response.double_clicked() {
        Some(Interaction::DoubleClick)
    } else if response.clicked() {
        Some(Interaction::Click)
    } else {
        None
    }
}
