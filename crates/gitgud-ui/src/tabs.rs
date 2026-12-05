//! The repository tabs, the new tab, and the tab shortcuts.

use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align2, Color32, FontFamily, FontId, Id, Key, Modifiers, Pos2, Rect, Sense, Stroke, Ui, pos2,
    vec2,
};
use gitgud_core::repos::{Action, TabSwitch};

use crate::app::ViewContext;
use crate::{fonts, theme};

const HEIGHT: f32 = 36.0;
/// Space above the tabs, showing the strip's color.
const TAB_TOP: f32 = 4.0;
const TAB_GAP: f32 = 2.0;
const STRIP_MARGIN: f32 = 6.0;
const PADDING_LEFT: f32 = 12.0;
const PADDING_RIGHT: f32 = 6.0;
const ICON_WIDTH: f32 = 14.0;
const CLOSE_SIZE: f32 = 20.0;
const PLUS_SIZE: f32 = 28.0;
/// Tabs shrink down to this width when they don't fit.
const MIN_TAB_WIDTH: f32 = 72.0;
const MAX_TAB_WIDTH: f32 = 240.0;

/// The view's state kept between frames.
#[derive(Default)]
pub struct Tabs {
    dragged: Option<DraggedTab>,
}

/// A repository's tab being dragged to another place.
#[derive(Clone, Copy, Debug)]
struct DraggedTab {
    index: usize,
    /// How far right the pointer moved since the drag started.
    offset_x: f32,
}

/// One tab of the strip.
struct TabLabel<'a> {
    icon: Option<&'static str>,
    text: &'a str,
}

pub fn show(ui: &mut Ui, state: &mut Tabs, view: &mut ViewContext) {
    for action in take_shortcuts(ui) {
        view.act(action);
    }

    // Without repositories the welcome screen shows instead.
    if view.repos.repos().is_empty() {
        state.dragged = None;
        return;
    }
    let palette = theme::palette(ui);
    egui::Panel::top("tabs")
        .exact_size(HEIGHT)
        .frame(egui::Frame::new().fill(palette.chrome))
        .show_separator_line(false)
        .show(ui, |ui| strip(ui, state, view));
}

/// Removes the tab shortcuts from this frame's key presses, returning what they ask.
fn take_shortcuts(ui: &mut Ui) -> Vec<Action> {
    let mut actions = Vec::new();
    ui.input_mut(|input| {
        input.events.retain(|event| {
            let egui::Event::Key {
                key,
                physical_key,
                pressed: true,
                modifiers,
                ..
            } = event
            else {
                return true;
            };
            match shortcut_action(*key, *physical_key, *modifiers) {
                Some(action) => {
                    actions.push(action);
                    false
                }
                None => true,
            }
        });
    });
    actions
}

/// Ctrl+T: new tab, Ctrl+W: close the selected tab, Ctrl+Shift+T: reopen the last closed one,
/// Ctrl+Tab / Ctrl+PageDown: next tab, Ctrl+Shift+Tab / Ctrl+PageUp: previous tab, Ctrl+1…8: that tab, Ctrl+9: the last one.
/// Letters are the typed ones (Ctrl+W is Ctrl+Z's key on AZERTY), digits the physical keys (shifted on AZERTY).
pub fn shortcut_action(
    key: Key,
    physical_key: Option<Key>,
    modifiers: Modifiers,
) -> Option<Action> {
    if !(modifiers.ctrl || modifiers.command) || modifiers.alt {
        return None;
    }
    let switch = match key {
        Key::Tab if modifiers.shift => Some(TabSwitch::Previous),
        Key::Tab | Key::PageDown => Some(TabSwitch::Next),
        Key::PageUp => Some(TabSwitch::Previous),
        _ if modifiers.shift => None,
        _ => digit(physical_key.unwrap_or(key)).map(TabSwitch::Number),
    };
    if let Some(switch) = switch {
        return Some(Action::SelectTab(switch));
    }
    match key {
        Key::T if modifiers.shift => Some(Action::ReopenClosedRepo),
        Key::T => Some(Action::OpenNewTab),
        Key::W if !modifiers.shift => Some(Action::CloseSelectedTab),
        _ => None,
    }
}

fn digit(key: Key) -> Option<u8> {
    Some(match key {
        Key::Num1 => 1,
        Key::Num2 => 2,
        Key::Num3 => 3,
        Key::Num4 => 4,
        Key::Num5 => 5,
        Key::Num6 => 6,
        Key::Num7 => 7,
        Key::Num8 => 8,
        Key::Num9 => 9,
        _ => return None,
    })
}

/// The index a dragged tab moves to ([`Action::MoveRepo`]'s `to`): after the other tabs whose center
/// is left of the dragged tab's center.
pub fn drop_index(tab_centers_x: &[f32], from: usize, offset_x: f32) -> usize {
    let Some(center_x) = tab_centers_x.get(from) else {
        return from;
    };
    let dragged_center_x = center_x + offset_x;
    tab_centers_x
        .iter()
        .enumerate()
        .filter(|(index, other_center_x)| *index != from && **other_center_x < dragged_center_x)
        .count()
}

/// How far a tab slides to make room while another one is dragged from `from` to `to`, in tab slots:
/// -1 left, 1 right.
pub fn slide_slots(index: usize, from: usize, to: usize) -> i8 {
    if from < index && index <= to {
        -1
    } else if to <= index && index < from {
        1
    } else {
        0
    }
}

/// The tabs' widths: their natural widths when they fit in `available_width`, else the widest ones
/// shrunk to a common width, never below [`MIN_TAB_WIDTH`].
pub fn fit_widths(natural_widths: &[f32], available_width: f32) -> Vec<f32> {
    let natural: Vec<f32> = natural_widths
        .iter()
        .map(|width| width.min(MAX_TAB_WIDTH))
        .collect();
    if natural.iter().sum::<f32>() <= available_width {
        return natural;
    }

    let mut ascending = natural.clone();
    ascending.sort_by(f32::total_cmp);
    let mut remaining_width = available_width;
    let mut remaining_count = ascending.len();
    for width in &ascending {
        if *width > remaining_width / remaining_count as f32 {
            break;
        }
        remaining_width -= width;
        remaining_count -= 1;
    }
    let max_width = (remaining_width / remaining_count.max(1) as f32).max(MIN_TAB_WIDTH);
    natural.iter().map(|width| width.min(max_width)).collect()
}

fn strip(ui: &mut Ui, state: &mut Tabs, view: &mut ViewContext) {
    let palette = theme::palette(ui);
    let bar = ui.max_rect();
    ui.painter().line_segment(
        [bar.left_bottom(), bar.right_bottom()],
        Stroke::new(1.0, palette.separator),
    );

    let all_repos = view.repos;
    let repos = all_repos.repos();
    let repo_count = repos.len();
    let new_tab_open = all_repos.is_new_tab_open();
    let mut labels: Vec<TabLabel> = repos
        .iter()
        .map(|repo| TabLabel {
            icon: Some(fonts::BRANCH),
            text: &repo.name,
        })
        .collect();
    if new_tab_open {
        labels.push(TabLabel {
            icon: None,
            text: "New tab",
        });
    }

    let font = FontId::new(theme::BODY_SIZE, FontFamily::Proportional);
    let natural_widths: Vec<f32> = labels
        .iter()
        .map(|label| {
            let text_width = ui
                .painter()
                .layout_no_wrap(label.text.to_string(), font.clone(), Color32::PLACEHOLDER)
                .size()
                .x;
            chrome_width(label) + text_width
        })
        .collect();
    let gaps = TAB_GAP * labels.len() as f32;
    let available_width = bar.width() - 2.0 * STRIP_MARGIN - PLUS_SIZE - gaps;
    let widths = fit_widths(&natural_widths, available_width);
    let mut left = bar.left() + STRIP_MARGIN;
    let rects: Vec<Rect> = widths
        .iter()
        .map(|width| {
            let rect = Rect::from_min_size(
                pos2(left, bar.top() + TAB_TOP),
                vec2(*width, bar.height() - TAB_TOP),
            );
            left += width + TAB_GAP;
            rect
        })
        .collect();

    let dragged = state.dragged.filter(|dragged| dragged.index < repo_count);
    let repo_centers_x: Vec<f32> = rects[..repo_count]
        .iter()
        .map(|rect| rect.center().x)
        .collect();
    let drop_to =
        dragged.map(|dragged| drop_index(&repo_centers_x, dragged.index, dragged.offset_x));
    let selected_index = (!all_repos.is_new_tab_selected())
        .then(|| all_repos.selected_index())
        .flatten();

    let mut dragged_tab_paint = None;
    for (index, repo) in repos.iter().enumerate() {
        let rect = rects[index];
        let id = Id::NULL.with(("repo_tab", &repo.id));
        let response = ui
            .interact(rect, id, Sense::click_and_drag())
            .on_hover_text(repo.cwd().display().to_string());
        let close = ui.interact(close_rect(rect), id.with("close"), Sense::click());
        let is_selected = selected_index == Some(index);

        if response.drag_started_by(egui::PointerButton::Primary) {
            state.dragged = Some(DraggedTab {
                index,
                offset_x: 0.0,
            });
            if !is_selected {
                view.act(Action::SelectRepo(index));
            }
        }
        if response.dragged()
            && let Some(dragged) = &mut state.dragged
        {
            dragged.offset_x += response.drag_delta().x;
        }
        if response.drag_stopped()
            && let Some(dragged) = state.dragged.take()
        {
            let to = drop_index(&repo_centers_x, dragged.index, dragged.offset_x);
            if to != dragged.index {
                view.act(Action::MoveRepo {
                    from: dragged.index,
                    to,
                });
            }
        }
        if close.clicked() || response.middle_clicked() {
            view.act(Action::CloseRepo(index));
        } else if response.clicked() && !is_selected {
            view.act(Action::SelectRepo(index));
        }

        let tab = TabPaint {
            label: &labels[index],
            is_selected,
            is_hovered: response.hovered(),
            is_close_hovered: close.hovered(),
        };
        match (dragged, drop_to) {
            (Some(dragged), Some(_)) if dragged.index == index => {
                // Painted last, over the others; kept inside the strip.
                let offset_x = dragged.offset_x.clamp(
                    rects[0].left() - rect.left(),
                    rects[repo_count - 1].right() - rect.right(),
                );
                dragged_tab_paint = Some((rect.translate(vec2(offset_x, 0.0)), tab));
            }
            (Some(dragged), Some(to)) => {
                let slide = f32::from(slide_slots(index, dragged.index, to));
                let dragged_width = rects[dragged.index].width() + TAB_GAP;
                paint_tab(ui, rect.translate(vec2(slide * dragged_width, 0.0)), &tab);
            }
            _ => paint_tab(ui, rect, &tab),
        }
    }
    if let Some((rect, tab)) = dragged_tab_paint {
        paint_tab(ui, rect, &tab);
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    }

    if new_tab_open {
        let rect = rects[repo_count];
        let id = Id::NULL.with("new_tab");
        let response = ui.interact(rect, id, Sense::click());
        let close = ui.interact(close_rect(rect), id.with("close"), Sense::click());
        if close.clicked() || response.middle_clicked() {
            view.act(Action::CloseNewTab);
        } else if response.clicked() {
            view.act(Action::SelectNewTab);
        }
        let tab = TabPaint {
            label: &labels[repo_count],
            is_selected: all_repos.is_new_tab_selected(),
            is_hovered: response.hovered(),
            is_close_hovered: close.hovered(),
        };
        paint_tab(ui, rect, &tab);
    }

    plus_button(
        ui,
        Rect::from_center_size(
            pos2(left + PLUS_SIZE / 2.0, bar.center().y),
            vec2(PLUS_SIZE, PLUS_SIZE),
        ),
        view,
    );
}

/// A tab's width besides its text.
fn chrome_width(label: &TabLabel) -> f32 {
    let icon_width = if label.icon.is_some() {
        ICON_WIDTH + 6.0
    } else {
        0.0
    };
    PADDING_LEFT + icon_width + 6.0 + CLOSE_SIZE + PADDING_RIGHT
}

fn close_rect(tab: Rect) -> Rect {
    Rect::from_center_size(
        pos2(
            tab.right() - PADDING_RIGHT - CLOSE_SIZE / 2.0,
            tab.center().y,
        ),
        vec2(CLOSE_SIZE, CLOSE_SIZE),
    )
}

struct TabPaint<'a> {
    label: &'a TabLabel<'a>,
    is_selected: bool,
    is_hovered: bool,
    is_close_hovered: bool,
}

/// A tab as a browser draws it: the selected one takes the page's color, underlined.
fn paint_tab(ui: &Ui, rect: Rect, tab: &TabPaint) {
    let palette = theme::palette(ui);
    let painter = ui.painter();
    let corner_radius = egui::CornerRadius {
        nw: 6,
        ne: 6,
        sw: 0,
        se: 0,
    };
    if tab.is_selected {
        painter.rect_filled(rect, corner_radius, palette.background);
        painter.line_segment(
            [
                rect.left_bottom() + vec2(0.0, -1.0),
                rect.right_bottom() + vec2(0.0, -1.0),
            ],
            Stroke::new(2.0, palette.primary),
        );
    } else if tab.is_hovered {
        painter.rect_filled(rect, corner_radius, palette.row_hover);
    }

    let text_color = if tab.is_selected || tab.is_hovered {
        palette.text_strong
    } else {
        palette.text
    };
    let mut left = rect.left() + PADDING_LEFT;
    if let Some(icon) = tab.label.icon {
        let icon_color = if tab.is_selected {
            palette.primary
        } else {
            palette.text_muted
        };
        painter.text(
            pos2(left, rect.center().y),
            Align2::LEFT_CENTER,
            icon,
            FontId::proportional(13.0),
            icon_color,
        );
        left += ICON_WIDTH + 6.0;
    }

    let close = close_rect(rect);
    let text_width = (close.left() - 6.0 - left).max(0.0);
    let font_family = if tab.is_selected {
        FontFamily::Name(fonts::SEMIBOLD.into())
    } else {
        FontFamily::Proportional
    };
    let mut job = LayoutJob::simple_singleline(
        tab.label.text.to_string(),
        FontId::new(theme::BODY_SIZE, font_family),
        text_color,
    );
    job.wrap = TextWrapping::truncate_at_width(text_width);
    let galley = painter.layout_job(job);
    painter.galley(
        Pos2::new(left, rect.center().y - galley.size().y / 2.0),
        galley,
        text_color,
    );

    if tab.is_close_hovered {
        painter.circle_filled(close.center(), CLOSE_SIZE / 2.0, palette.row_hover);
    }
    if tab.is_selected || tab.is_hovered {
        painter.text(
            close.center(),
            Align2::CENTER_CENTER,
            fonts::CLOSE,
            FontId::proportional(11.0),
            if tab.is_close_hovered {
                palette.text_strong
            } else {
                palette.text_muted
            },
        );
    }
}

fn plus_button(ui: &Ui, rect: Rect, view: &mut ViewContext) {
    let palette = theme::palette(ui);
    let response = ui
        .interact(rect, Id::NULL.with("new_tab_button"), Sense::click())
        .on_hover_text("New tab (Ctrl+T)");
    let painter = ui.painter();
    if response.hovered() {
        painter.circle_filled(rect.center(), PLUS_SIZE / 2.0, palette.row_hover);
    }
    let color = if response.hovered() {
        palette.text_strong
    } else {
        palette.text
    };
    let center = rect.center();
    let arm = 6.0;
    let stroke = Stroke::new(1.5, color);
    painter.line_segment([center - vec2(arm, 0.0), center + vec2(arm, 0.0)], stroke);
    painter.line_segment([center - vec2(0.0, arm), center + vec2(0.0, arm)], stroke);
    if response.clicked() {
        view.act(Action::OpenNewTab);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CTRL: Modifiers = Modifiers::CTRL;
    const CTRL_SHIFT: Modifiers = Modifiers {
        shift: true,
        ..Modifiers::CTRL
    };

    #[test]
    fn tab_shortcuts() {
        assert_eq!(
            shortcut_action(Key::T, Some(Key::T), CTRL),
            Some(Action::OpenNewTab)
        );
        assert_eq!(
            shortcut_action(Key::T, Some(Key::T), CTRL_SHIFT),
            Some(Action::ReopenClosedRepo)
        );
        assert_eq!(
            shortcut_action(Key::W, Some(Key::Z), CTRL),
            Some(Action::CloseSelectedTab)
        );
        assert_eq!(shortcut_action(Key::W, Some(Key::W), CTRL_SHIFT), None);
        assert_eq!(
            shortcut_action(Key::Tab, None, CTRL),
            Some(Action::SelectTab(TabSwitch::Next))
        );
        assert_eq!(
            shortcut_action(Key::Tab, None, CTRL_SHIFT),
            Some(Action::SelectTab(TabSwitch::Previous))
        );
        assert_eq!(
            shortcut_action(Key::PageUp, None, CTRL),
            Some(Action::SelectTab(TabSwitch::Previous))
        );
        assert_eq!(
            shortcut_action(Key::PageDown, None, CTRL),
            Some(Action::SelectTab(TabSwitch::Next))
        );
    }

    #[test]
    fn digits_are_the_physical_keys() {
        // AZERTY: the 1 key types "&".
        assert_eq!(
            shortcut_action(Key::Num1, Some(Key::Num1), CTRL),
            Some(Action::SelectTab(TabSwitch::Number(1)))
        );
        assert_eq!(
            shortcut_action(Key::Minus, Some(Key::Num6), CTRL),
            Some(Action::SelectTab(TabSwitch::Number(6)))
        );
        assert_eq!(
            shortcut_action(Key::Num1, Some(Key::Num1), CTRL_SHIFT),
            None
        );
        assert_eq!(shortcut_action(Key::Num0, Some(Key::Num0), CTRL), None);
    }

    #[test]
    fn shortcuts_need_ctrl_without_alt() {
        assert_eq!(shortcut_action(Key::T, Some(Key::T), Modifiers::NONE), None);
        assert_eq!(shortcut_action(Key::Tab, None, Modifiers::SHIFT), None);
        let ctrl_alt = Modifiers {
            alt: true,
            ..Modifiers::CTRL
        };
        assert_eq!(shortcut_action(Key::T, Some(Key::T), ctrl_alt), None);
        assert_eq!(shortcut_action(Key::A, Some(Key::A), CTRL), None);
    }

    #[test]
    fn a_tab_dropped_takes_the_place_its_center_reaches() {
        let centers = [50.0, 150.0, 250.0, 350.0];
        assert_eq!(drop_index(&centers, 1, 0.0), 1);
        assert_eq!(drop_index(&centers, 1, 40.0), 1);
        assert_eq!(drop_index(&centers, 1, 110.0), 2);
        assert_eq!(drop_index(&centers, 1, 1000.0), 3);
        assert_eq!(drop_index(&centers, 1, -110.0), 0);
        assert_eq!(drop_index(&centers, 3, -1000.0), 0);
        assert_eq!(drop_index(&centers, 0, 210.0), 2);
        assert_eq!(drop_index(&centers, 9, 0.0), 9);
    }

    #[test]
    fn tabs_between_slide_to_make_room() {
        // Tab 1 dragged to 3: 2 and 3 slide left.
        let slides: Vec<i8> = (0..5).map(|index| slide_slots(index, 1, 3)).collect();
        assert_eq!(slides, [0, 0, -1, -1, 0]);
        // Tab 3 dragged to 0: 0 to 2 slide right.
        let slides: Vec<i8> = (0..5).map(|index| slide_slots(index, 3, 0)).collect();
        assert_eq!(slides, [1, 1, 1, 0, 0]);
        let slides: Vec<i8> = (0..3).map(|index| slide_slots(index, 1, 1)).collect();
        assert_eq!(slides, [0, 0, 0]);
    }

    #[test]
    fn tabs_that_fit_keep_their_width() {
        assert_eq!(fit_widths(&[100.0, 120.0], 500.0), [100.0, 120.0]);
        assert_eq!(fit_widths(&[400.0], 500.0), [MAX_TAB_WIDTH]);
    }

    #[test]
    fn the_widest_tabs_shrink_first() {
        assert_eq!(
            fit_widths(&[100.0, 200.0, 220.0], 400.0),
            [100.0, 150.0, 150.0]
        );
        assert_eq!(fit_widths(&[200.0, 200.0], 300.0), [150.0, 150.0]);
    }

    #[test]
    fn tabs_never_shrink_below_the_minimum() {
        assert_eq!(fit_widths(&[200.0, 200.0, 200.0], 90.0), [MIN_TAB_WIDTH; 3]);
    }
}
