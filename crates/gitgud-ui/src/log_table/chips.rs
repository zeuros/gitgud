//! The branch and tag chips of a log row, as wide as their text: the first one with a +N badge, all of them stacked
//! downwards and full width while the cell is hovered.

use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align2, CornerRadius, FontId, LayerId, Order, Painter, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, UiBuilder, pos2, vec2,
};
use gitgud_core::repos::Repo;
use gitgud_git::branch::{LocalAndRemoteBranch, normalized_branch_name};
use gitgud_git::tag::LocalAndRemoteTag;

use super::graph;
use crate::drag_drop::{DragItem, DropHighlight};
use crate::theme::Palette;

const CHECK: &str = "\u{f00c}";
const LAPTOP: &str = "\u{f109}";
const GITHUB: &str = "\u{f09b}";
const TREE: &str = "\u{f1bb}";
const UNLINK: &str = "\u{f127}";
const TAG: &str = "\u{f02b}";

const CHIP_HEIGHT: f32 = 26.0;
/// Between the tops of two stacked chips.
const STACK_STEP: f32 = 30.0;
/// How long the stack takes to unfold, the share of it spent staggering the chips, and the hovered chip's nudge.
const UNFOLD_SECONDS: f32 = 0.22;
const STAGGER: f32 = 0.5;
const NUDGE_PX: f32 = 3.0;
const NUDGE_SECONDS: f32 = 0.1;
const MARGIN_LEFT: f32 = 6.0;
/// Room kept on the chip's right for the +N badge.
const BADGE_WIDTH: f32 = 30.0;
/// Between the chip's border and its text: 8px padding plus the 1px border.
const PADDING_X: f32 = 9.0;
/// The narrowest a chip is squeezed to in a narrow column.
const MIN_WIDTH: f32 = 40.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Chip<'a> {
    DetachedHead,
    Branch(LocalAndRemoteBranch<'a>),
    Tag(&'a LocalAndRemoteTag),
}

/// The chips of the commit `sha`: the detached HEAD, the branches, then the tags.
pub fn chips_at<'a>(repo: &'a Repo, sha: &str) -> Vec<Chip<'a>> {
    let detached_head = repo.data().detached_head_sha.as_deref() == Some(sha);
    let tags = repo.tags_by_sha_and_name().get(sha).into_iter().flatten();
    detached_head
        .then_some(Chip::DetachedHead)
        .into_iter()
        .chain(repo.branch_pairs_at(sha).into_iter().map(Chip::Branch))
        .chain(tags.map(Chip::Tag))
        .collect()
}

/// What dragging a chip drags: its branch, local first, or its tag if local.
pub fn drag_item(chip: &Chip) -> Option<DragItem> {
    match chip {
        Chip::DetachedHead => None,
        Chip::Branch(pair) => pair
            .local_branch
            .or(pair.remote_branch)
            .map(|branch| DragItem::Branch(branch.clone())),
        Chip::Tag(tag) => tag.local.is_some().then(|| DragItem::Tag((*tag).clone())),
    }
}

/// The index of the chip at `pos`, among `chip_rects`.
pub fn chip_index_at(chip_rects: &[Rect], pos: Pos2) -> Option<usize> {
    chip_rects.iter().position(|rect| rect.contains(pos))
}

/// The layer the unfolded stack is drawn and pointed on, above the rows it spills over.
fn stack_layer(ui: &egui::Ui) -> LayerId {
    LayerId::new(Order::Tooltip, ui.make_persistent_id("log_chips"))
}

/// The unfolded stack's chips take the pointer from the rows below them: one response per chip, in order.
pub fn interact_stack(ui: &egui::Ui, id: egui::Id, chip_rects: &[Rect]) -> Vec<Response> {
    let stack = chip_rects
        .iter()
        .fold(Rect::NOTHING, |all, rect| all.union(*rect));
    let stack_ui = egui::Ui::new(
        ui.ctx().clone(),
        id.with("stack_ui"),
        UiBuilder::new().layer_id(stack_layer(ui)).max_rect(stack),
    );
    chip_rects
        .iter()
        .enumerate()
        .map(|(index, rect)| {
            stack_ui.interact(*rect, id.with(("chip", index)), Sense::click_and_drag())
        })
        .collect()
}

/// A chip's text, its icons around the name: checked out, then where the branch is (another worktree, local, remote).
pub fn chip_text(chip: &Chip, other_worktree_of: impl Fn(&str) -> bool) -> String {
    match chip {
        Chip::DetachedHead => format!("{CHECK} HEAD (detached) {UNLINK}"),
        Chip::Branch(pair) => {
            let Some(branch) = pair.local_branch.or(pair.remote_branch) else {
                return String::new();
            };
            let mut text = String::new();
            if pair.local_branch.is_some_and(|local| local.is_head_pointed) {
                text.push_str(CHECK);
                text.push(' ');
            }
            text.push_str(normalized_branch_name(&branch.name));
            if pair
                .local_branch
                .is_some_and(|local| other_worktree_of(&local.name))
            {
                text.push(' ');
                text.push_str(TREE);
            }
            if pair.local_branch.is_some() {
                text.push(' ');
                text.push_str(LAPTOP);
            }
            if pair.remote_branch.is_some() {
                text.push(' ');
                text.push_str(GITHUB);
            }
            text
        }
        Chip::Tag(tag) => {
            let mut text = format!("{TAG} {}", tag.name);
            if tag.local.is_some() {
                text.push(' ');
                text.push_str(LAPTOP);
            }
            if tag.remote.is_some() {
                text.push(' ');
                text.push_str(GITHUB);
            }
            text
        }
    }
}

/// Draws the chips of a row in `cell`, hue-rotated like the commit's `lane`; all of them, full width, while `hovered`;
/// lit up as a drop target by `drop_highlight`. Returns the drawn chips' rects, in order.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    ui: &egui::Ui,
    id: egui::Id,
    cell: Rect,
    chips: &[Chip],
    repo: &Repo,
    (lane, palette): (usize, &Palette),
    hovered: bool,
    drop_highlight: Option<DropHighlight>,
) -> Vec<Rect> {
    let Some(first) = chips.first() else {
        return Vec::new();
    };
    let other_worktree_of = |name: &str| repo.other_worktree_of(name).is_some();
    let left = cell.left() + MARGIN_LEFT;
    let top = |index: usize| cell.center().y - CHIP_HEIGHT / 2.0 + index as f32 * STACK_STEP;

    if hovered {
        return draw_stack(
            ui,
            id,
            chips,
            left,
            &top,
            (lane, palette, drop_highlight),
            &other_worktree_of,
        );
    }
    ui.ctx()
        .animate_bool_with_time(id.with("unfold"), false, UNFOLD_SECONDS);
    let painter = ui.painter().with_clip_rect(cell.intersect(ui.clip_rect()));
    let max_width = (cell.right() - left - BADGE_WIDTH).max(MIN_WIDTH);
    let text = chip_text(first, other_worktree_of);
    let rect = draw_chip(
        &painter,
        pos2(left, top(0)),
        &text,
        max_width,
        (lane, palette),
        drop_highlight,
    );
    if chips.len() > 1 {
        painter.text(
            pos2(rect.right() + BADGE_WIDTH / 2.0, cell.center().y),
            Align2::CENTER_CENTER,
            format!("+{}", chips.len() - 1),
            FontId::proportional(12.0),
            palette.text_strong,
        );
    }
    vec![rect]
}

/// Draws the stacked chips: each slides from the first one's place to its own, staggered and fading in; the pointed one nudges right.
/// Returns the chips' rects at rest.
fn draw_stack(
    ui: &egui::Ui,
    id: egui::Id,
    chips: &[Chip],
    left: f32,
    top: &dyn Fn(usize) -> f32,
    (lane, palette, drop_highlight): (usize, &Palette, Option<DropHighlight>),
    other_worktree_of: &dyn Fn(&str) -> bool,
) -> Vec<Rect> {
    let ctx = ui.ctx();
    let unfolded = ctx.animate_bool_with_time(id.with("unfold"), true, UNFOLD_SECONDS);
    let layer = stack_layer(ui);
    let pointer = ui.input(|input| input.pointer.hover_pos());
    let last_index = (chips.len() - 1).max(1) as f32;
    chips
        .iter()
        .enumerate()
        .map(|(index, chip)| {
            // Chip `index` starts moving once `index / last_index` of the stagger has passed.
            let progress = ((unfolded - STAGGER * index as f32 / last_index) / (1.0 - STAGGER))
                .clamp(0.0, 1.0);
            let eased = 1.0 - (1.0 - progress).powi(3);
            let slot = pos2(left, top(index));
            let width_id = id.with(("chip_width", index));
            let width: Option<f32> = ctx.data(|data| data.get_temp(width_id));
            let is_pointed = pointer.zip(width).is_some_and(|(pos, width)| {
                Rect::from_min_size(slot, vec2(width, CHIP_HEIGHT)).contains(pos)
            });
            let nudge = NUDGE_PX
                * ctx.animate_bool_with_time(id.with(("nudge", index)), is_pointed, NUDGE_SECONDS);
            let mut painter = ctx.layer_painter(layer);
            painter.set_opacity(if index == 0 { 1.0 } else { progress });
            let origin = pos2(slot.x + nudge, top(0) + (slot.y - top(0)) * eased);
            let text = chip_text(chip, other_worktree_of);
            let rect = draw_chip(
                &painter,
                origin,
                &text,
                f32::INFINITY,
                (lane, palette),
                drop_highlight,
            );
            ctx.data_mut(|data| data.insert_temp(width_id, rect.width()));
            Rect::from_min_size(slot, rect.size())
        })
        .collect()
}

/// The width of a chip around a text `text_width` wide, at most `max_width`.
pub fn chip_width(text_width: f32, max_width: f32) -> f32 {
    (text_width + 2.0 * PADDING_X).min(max_width)
}

/// Draws a chip at `top_left`, fitting `text` up to `max_width` and eliding the rest; returns its rect.
fn draw_chip(
    painter: &Painter,
    top_left: Pos2,
    text: &str,
    max_width: f32,
    (lane, palette): (usize, &Palette),
    drop_highlight: Option<DropHighlight>,
) -> Rect {
    let mut job = LayoutJob::simple_singleline(
        text.to_string(),
        FontId::proportional(13.0),
        palette.text_strong,
    );
    job.wrap = TextWrapping::truncate_at_width(max_width - 2.0 * PADDING_X);
    let galley = painter.layout_job(job);
    let rect = Rect::from_min_size(
        top_left,
        vec2(chip_width(galley.size().x, max_width), CHIP_HEIGHT),
    );
    let radius = CornerRadius::same(3);
    painter.add(palette.chip_shadow.as_shape(rect, radius));
    let fill = graph::lane_color(lane, palette.chip_fill);
    let (fill, stroke) = match drop_highlight {
        None => (
            fill,
            Stroke::new(1.0, graph::lane_color(lane, palette.chip_border)),
        ),
        Some(DropHighlight::Candidate) => {
            (fill, Stroke::new(1.0, palette.primary.gamma_multiply(0.5)))
        }
        Some(DropHighlight::Hovered) => (
            fill.lerp_to_gamma(palette.primary, 0.3),
            Stroke::new(2.0, palette.primary),
        ),
    };
    painter.rect(rect, radius, fill, stroke, StrokeKind::Inside);
    let text_top = rect.center().y - galley.size().y / 2.0;
    painter.galley(
        pos2(rect.left() + PADDING_X, text_top),
        galley,
        palette.text_strong,
    );
    rect
}

#[cfg(test)]
mod tests;
