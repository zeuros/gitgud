//! The commit graph: the layout of the log's rows, cached per repository revision, and its drawing, edges first,
//! only those crossing the visible rows.

use std::ops::Range;
use std::path::PathBuf;

use egui::epaint::{QuadraticBezierShape, RectShape};
use egui::{
    Align2, Color32, FontFamily, FontId, Id, Painter, Pos2, Rect, Shape, Stroke, TextureHandle,
    TextureOptions, Vec2, pos2, vec2,
};
use gitgud_core::graph::{Edge, GraphLayout, MainTip, layout_graph};
use gitgud_core::repos::{INDEX_ROW_SHA, Repo};
use gitgud_git::commit::{Commit, CommitIdentity};

use crate::theme::Palette;
use crate::{avatar, fonts};

pub const NODE_DIAMETER: f32 = 26.0;
pub const NODE_RADIUS: f32 = NODE_DIAMETER / 2.0;
pub const ROW_HEIGHT: f32 = NODE_DIAMETER + 8.0;
const PAD_LEFT: f32 = 8.0;
/// Commits and edges of the trees other than HEAD's (unrelated histories).
const OTHER_TREE_ALPHA: f32 = 0.45;
pub const EDGE_WIDTH: f32 = 2.0;
/// The picture inside a commit's node, clipped by the node's circle.
const AVATAR_SHARE: f32 = 0.91;
const LANE_COLOR_COUNT: usize = 7;
/// A stash's node: a chest in a dashed frame, white on transparent, tinted with its lane's color.
const STASH_IMAGE: &[u8] = include_bytes!("../../assets/images/stash-chest.png");

/// The color of `lane`: `base` hue-rotated by `lane / 7` of a turn, so neighbor lanes differ.
pub fn lane_color(lane: usize, base: Color32) -> Color32 {
    let mut hsva = egui::ecolor::HsvaGamma::from(base);
    hsva.h = (hsva.h + (lane % LANE_COLOR_COUNT) as f32 / LANE_COLOR_COUNT as f32).fract();
    Color32::from(hsva)
}

/// The center of a commit in `lane`, from the graph column's left.
pub fn lane_x(lane: usize) -> f32 {
    PAD_LEFT + NODE_RADIUS + lane as f32 * NODE_DIAMETER
}

/// The center of `row`, from the log's top.
pub fn row_y(row: usize) -> f32 {
    row as f32 * ROW_HEIGHT + ROW_HEIGHT / 2.0
}

/// One stroke of an edge, from the log's top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EdgeSegment {
    Line(Pos2, Pos2),
    /// A rounded corner: from, control point, to.
    Corner(Pos2, Pos2, Pos2),
}

/// A child → parent edge: sideways from the child to the edge's lane (a merged parent), down the lane, then sideways
/// into the parent (a lane ending on a branching point), with rounded corners.
pub fn edge_segments(edge: &Edge) -> Vec<EdgeSegment> {
    let x_child = lane_x(edge.child_lane);
    let y_child = row_y(edge.child_row);
    let x_parent = lane_x(edge.parent_lane);
    let y_parent = row_y(edge.parent_row);
    let x_lane = lane_x(edge.lane);
    let mut segments = Vec::with_capacity(5);

    let top = if edge.lane == edge.child_lane {
        pos2(x_lane, y_child + NODE_RADIUS)
    } else {
        let towards_lane = (x_lane - x_child).signum();
        let corner_start = pos2(x_lane - towards_lane * NODE_RADIUS, y_child);
        segments.push(EdgeSegment::Line(
            pos2(x_child + towards_lane * NODE_RADIUS, y_child),
            corner_start,
        ));
        let below_corner = pos2(x_lane, y_child + NODE_RADIUS);
        segments.push(EdgeSegment::Corner(
            corner_start,
            pos2(x_lane, y_child),
            below_corner,
        ));
        below_corner
    };

    let bottom = pos2(x_lane, y_parent - NODE_RADIUS);
    segments.push(EdgeSegment::Line(top, bottom));

    if edge.lane != edge.parent_lane {
        let towards_parent = (x_parent - x_lane).signum();
        let corner_end = pos2(x_lane + towards_parent * NODE_RADIUS, y_parent);
        segments.push(EdgeSegment::Corner(
            bottom,
            pos2(x_lane, y_parent),
            corner_end,
        ));
        segments.push(EdgeSegment::Line(
            corner_end,
            pos2(x_parent - towards_parent * NODE_RADIUS, y_parent),
        ));
    }
    segments
}

/// Up to two letters: the first letters of the first two words of `name`.
pub fn initials(name: &str) -> String {
    name.split_whitespace()
        .take(2)
        .filter_map(|word| word.chars().next())
        .flat_map(char::to_uppercase)
        .collect()
}

/// The log's graph rows: the working tree's row (a commit whose parent is HEAD) first when shown, then the commits.
fn graph_log(repo: &Repo) -> Vec<Commit> {
    let index_parent_shas = repo
        .head_sha()
        .filter(|sha| repo.log_index_of(sha).is_some())
        .map(|sha| vec![sha.to_string()])
        .unwrap_or_default();
    let index_commit = Commit {
        sha: INDEX_ROW_SHA.to_string(),
        parent_shas: index_parent_shas,
        ..Commit::default()
    };
    let commits = repo.data().logs.iter().map(|commit| Commit {
        sha: commit.sha.clone(),
        parent_shas: commit.parent_shas.clone(),
        ..Commit::default()
    });
    let working_tree_row = (super::first_commit_row(repo) == 1).then_some(index_commit);
    working_tree_row.into_iter().chain(commits).collect()
}

/// The work in progress when its row shows, else the checked out commit.
fn main_tip(repo: &Repo) -> MainTip {
    if super::first_commit_row(repo) == 1 {
        return MainTip::WorkInProgress;
    }
    repo.head_sha()
        .and_then(|sha| repo.log_index_of(sha))
        .map_or(MainTip::None, MainTip::Head)
}

/// The graph of the repository last drawn, laid out again when it changes.
#[derive(Default)]
pub struct GraphCache {
    key: Option<(PathBuf, u64)>,
    layout: GraphLayout,
}

impl GraphCache {
    pub fn layout_for(&mut self, repo: &Repo) -> &GraphLayout {
        let key = (repo.id.clone(), repo.revision());
        if self.key.as_ref() != Some(&key) {
            self.layout = layout_graph(&graph_log(repo), main_tip(repo));
            self.key = Some(key);
        }
        &self.layout
    }
}

/// What a row's node shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NodeKind<'a> {
    WorkingTree,
    Stash,
    Merge,
    Commit {
        author: &'a CommitIdentity,
        is_root: bool,
    },
}

/// The node of `commit`, the working tree's without one; `is_stash` when the commit is a stash's index commit.
pub fn node_kind(commit: Option<&Commit>, is_stash: bool) -> NodeKind<'_> {
    match commit {
        None => NodeKind::WorkingTree,
        Some(_) if is_stash => NodeKind::Stash,
        Some(commit) if commit.parent_shas.len() > 1 => NodeKind::Merge,
        Some(commit) => NodeKind::Commit {
            author: &commit.author,
            is_root: commit.parent_shas.is_empty(),
        },
    }
}

/// Draws the edges crossing `rows`, then their nodes; `origin` is the graph column's left at the log's top.
pub fn draw(
    painter: &Painter,
    origin: Pos2,
    layout: &GraphLayout,
    rows: Range<usize>,
    repo: &Repo,
    palette: &Palette,
) {
    let commits = &repo.data().logs;
    let first_commit_row = super::first_commit_row(repo);
    let lane_base = palette.lane_base;
    let offset = origin.to_vec2();
    let faded = |color: Color32, other_tree: bool| {
        if other_tree {
            color.gamma_multiply(OTHER_TREE_ALPHA)
        } else {
            color
        }
    };

    for edge in layout.edges_in_rows(rows.clone()) {
        let stroke = Stroke::new(
            EDGE_WIDTH,
            faded(lane_color(edge.lane, lane_base), edge.other_tree),
        );
        let points = edge_points(&edge_segments(edge), offset);
        if edge.from_work_in_progress {
            painter.extend(Shape::dashed_line(&points, stroke, 3.0, 3.0));
        } else {
            painter.add(Shape::line(points, stroke));
        }
    }

    for row in rows {
        let Some(graph_row) = layout.rows.get(row) else {
            break;
        };
        let center = pos2(lane_x(graph_row.lane), row_y(row)) + offset;
        let color = faded(lane_color(graph_row.lane, lane_base), graph_row.other_tree);
        let commit = super::commit_at_row(commits, first_commit_row, row);
        let is_stash = commit.is_some_and(|commit| repo.stash_shown_at(&commit.sha).is_some());
        draw_node(painter, center, node_kind(commit, is_stash), color, palette);
    }
}

fn edge_points(segments: &[EdgeSegment], offset: Vec2) -> Vec<Pos2> {
    let mut points = Vec::new();
    for segment in segments {
        match *segment {
            EdgeSegment::Line(from, to) => {
                points.push(from + offset);
                points.push(to + offset);
            }
            EdgeSegment::Corner(from, control, to) => {
                let curve = QuadraticBezierShape::from_points_stroke(
                    [from + offset, control + offset, to + offset],
                    false,
                    Color32::TRANSPARENT,
                    Stroke::NONE,
                );
                points.extend(curve.flatten(Some(0.5)));
            }
        }
    }
    points.dedup();
    points
}

fn draw_node(painter: &Painter, center: Pos2, kind: NodeKind, color: Color32, palette: &Palette) {
    let node_rect = Rect::from_center_size(center, Vec2::splat(NODE_DIAMETER));
    if kind == NodeKind::Stash {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.image(stash_texture(painter.ctx()).id(), node_rect, uv, color);
        return;
    }
    painter.add(palette.node_shadow.as_shape(node_rect, NODE_RADIUS));
    match kind {
        NodeKind::Stash => {}
        NodeKind::WorkingTree => {
            painter.circle_filled(center, NODE_RADIUS - 1.0, palette.background);
            let circle: Vec<Pos2> = (0..=48)
                .map(|step| {
                    let angle = step as f32 / 48.0 * std::f32::consts::TAU;
                    center + (NODE_RADIUS - 1.0) * Vec2::angled(angle)
                })
                .collect();
            painter.extend(Shape::dashed_line(
                &circle,
                Stroke::new(EDGE_WIDTH, color),
                3.0,
                3.0,
            ));
        }
        NodeKind::Merge => {
            painter.circle_filled(center, NODE_RADIUS / 2.3, color);
            painter.circle_stroke(center, NODE_RADIUS / 1.4, Stroke::new(EDGE_WIDTH, color));
        }
        NodeKind::Commit { author, is_root } => {
            match avatar::picture(painter.ctx(), &author.email) {
                Some(texture) => {
                    painter.circle_filled(center, NODE_RADIUS, palette.avatar_ring);
                    let half_side = NODE_RADIUS * AVATAR_SHARE;
                    let rect = Rect::from_center_size(center, Vec2::splat(half_side * 2.0));
                    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                    painter.add(
                        RectShape::filled(rect, clipped_corner_radius(half_side), Color32::WHITE)
                            .with_texture(texture.id(), uv),
                    );
                    painter.circle_stroke(center, NODE_RADIUS, Stroke::new(EDGE_WIDTH, color));
                }
                None => {
                    painter.circle_filled(center, NODE_RADIUS, color);
                    painter.text(
                        center + vec2(0.0, 1.0),
                        Align2::CENTER_CENTER,
                        initials(&author.name),
                        FontId::new(13.0, FontFamily::Name(fonts::BOLD.into())),
                        Color32::WHITE,
                    );
                }
            }
            if is_root {
                draw_root_cap(painter, center, color);
            }
        }
    }
}

/// The stash node's picture, decoded once per context.
fn stash_texture(ctx: &egui::Context) -> TextureHandle {
    let id = Id::unique("stash_texture");
    if let Some(texture) = ctx.data(|data| data.get_temp::<TextureHandle>(id)) {
        return texture;
    }
    let rgba = image::load_from_memory(STASH_IMAGE)
        .expect("the stash picture is a valid PNG")
        .to_rgba8();
    let size = [rgba.width() as usize, rgba.height() as usize];
    let image = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
    let texture = ctx.load_texture("stash", image, TextureOptions::LINEAR);
    ctx.data_mut(|data| data.insert_temp(id, texture.clone()));
    texture
}

/// The corner radius that makes a square of `half_side` look clipped by the node's circle: its corners touch it.
fn clipped_corner_radius(half_side: f32) -> f32 {
    let sqrt_2 = std::f32::consts::SQRT_2;
    ((sqrt_2 * half_side - NODE_RADIUS) / (sqrt_2 - 1.0)).max(0.0)
}

/// A ground symbol (⏚) under a root commit: its history ends here, a commit drawn below in the same lane belongs to
/// another tree.
fn draw_root_cap(painter: &Painter, center: Pos2, color: Color32) {
    let stroke = Stroke::new(EDGE_WIDTH, color);
    let top = center + vec2(0.0, NODE_RADIUS);
    painter.line_segment([top, top + vec2(0.0, 3.0)], stroke);
    painter.line_segment([top + vec2(-7.0, 3.0), top + vec2(7.0, 3.0)], stroke);
    painter.line_segment([top + vec2(-3.5, 6.0), top + vec2(3.5, 6.0)], stroke);
}

#[cfg(test)]
mod tests;
