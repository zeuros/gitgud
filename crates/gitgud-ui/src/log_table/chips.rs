//! The branch and tag chips of a log row, as wide as their text: the first one with a +N badge, all of them stacked
//! downwards and full width while the cell is hovered.

use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Align2, CornerRadius, FontId, LayerId, Order, Painter, Pos2, Rect, Stroke, StrokeKind, pos2,
    vec2,
};
use gitgud_core::repos::Repo;
use gitgud_git::branch::{LocalAndRemoteBranch, normalized_branch_name};
use gitgud_git::tag::LocalAndRemoteTag;

use super::graph;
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

/// Draws the chips of a row in `cell`, hue-rotated like the commit's `lane`; all of them, full width, while `hovered`.
/// Returns the drawn chips' rects, in order.
pub fn draw(
    ui: &egui::Ui,
    cell: Rect,
    chips: &[Chip],
    repo: &Repo,
    lane: usize,
    palette: &Palette,
    hovered: bool,
) -> Vec<Rect> {
    let Some(first) = chips.first() else {
        return Vec::new();
    };
    let other_worktree_of = |name: &str| repo.other_worktree_of(name).is_some();
    let left = cell.left() + MARGIN_LEFT;
    let top = |index: usize| cell.center().y - CHIP_HEIGHT / 2.0 + index as f32 * STACK_STEP;

    if hovered {
        let layer = LayerId::new(Order::Tooltip, ui.make_persistent_id("log_chips"));
        let stack_painter = ui.ctx().layer_painter(layer);
        return chips
            .iter()
            .enumerate()
            .map(|(index, chip)| {
                let text = chip_text(chip, other_worktree_of);
                draw_chip(
                    &stack_painter,
                    pos2(left, top(index)),
                    &text,
                    f32::INFINITY,
                    lane,
                    palette,
                )
            })
            .collect();
    }
    let painter = ui.painter().with_clip_rect(cell.intersect(ui.clip_rect()));
    let max_width = (cell.right() - left - BADGE_WIDTH).max(MIN_WIDTH);
    let text = chip_text(first, other_worktree_of);
    let rect = draw_chip(
        &painter,
        pos2(left, top(0)),
        &text,
        max_width,
        lane,
        palette,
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
    lane: usize,
    palette: &Palette,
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
    painter.rect(
        rect,
        radius,
        graph::lane_color(lane, palette.chip_fill),
        Stroke::new(1.0, graph::lane_color(lane, palette.chip_border)),
        StrokeKind::Inside,
    );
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
