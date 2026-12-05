//! The commit graph: the layout of the log's rows, cached per repository revision, and its drawing, edges first,
//! only those crossing the visible rows.

use std::ops::Range;
use std::path::PathBuf;

use egui::epaint::QuadraticBezierShape;
use egui::{Align2, Color32, FontFamily, FontId, Painter, Pos2, Shape, Stroke, Vec2, pos2, vec2};
use gitgud_core::graph::{Edge, GraphLayout, MainTip, layout_graph};
use gitgud_core::repos::{INDEX_ROW_SHA, Repo};
use gitgud_git::commit::Commit;

use crate::fonts;

pub const NODE_DIAMETER: f32 = 26.0;
pub const NODE_RADIUS: f32 = NODE_DIAMETER / 2.0;
pub const ROW_HEIGHT: f32 = NODE_DIAMETER + 8.0;
const PAD_LEFT: f32 = 8.0;
/// Commits and edges of the trees other than HEAD's (unrelated histories).
const OTHER_TREE_ALPHA: f32 = 0.45;
const EDGE_WIDTH: f32 = 2.0;
const LANE_COLOR_COUNT: usize = 7;

/// The base lane colors: lane `n` is the base hue-rotated by `n / 7` of a turn.
const DARK_BASE_COLOR: Color32 = Color32::from_rgb(188, 135, 198);
const LIGHT_BASE_COLOR: Color32 = Color32::from_rgb(183, 144, 183);

/// The color of `lane`: hue-rotated variants of a base color, so neighbor lanes differ.
pub fn lane_color(lane: usize, dark: bool) -> Color32 {
    let base = if dark {
        DARK_BASE_COLOR
    } else {
        LIGHT_BASE_COLOR
    };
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

/// The log's graph rows: the working tree's row (a commit whose parent is HEAD) first, then the commits.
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
    std::iter::once(index_commit).chain(commits).collect()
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
            self.layout = layout_graph(&graph_log(repo), MainTip::WorkInProgress);
            self.key = Some(key);
        }
        &self.layout
    }
}

/// What a row's node shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NodeKind<'a> {
    WorkingTree,
    Merge,
    Commit { author_name: &'a str, is_root: bool },
}

pub fn node_kind(row: usize, commits: &[Commit]) -> NodeKind<'_> {
    match row.checked_sub(1).and_then(|index| commits.get(index)) {
        None => NodeKind::WorkingTree,
        Some(commit) if commit.parent_shas.len() > 1 => NodeKind::Merge,
        Some(commit) => NodeKind::Commit {
            author_name: &commit.author.name,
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
    commits: &[Commit],
    dark: bool,
    background: Color32,
) {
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
            faded(lane_color(edge.lane, dark), edge.other_tree),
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
        let color = faded(lane_color(graph_row.lane, dark), graph_row.other_tree);
        draw_node(painter, center, node_kind(row, commits), color, background);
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

fn draw_node(painter: &Painter, center: Pos2, kind: NodeKind, color: Color32, background: Color32) {
    match kind {
        NodeKind::WorkingTree => {
            painter.circle_filled(center, NODE_RADIUS - 1.0, background);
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
        NodeKind::Commit {
            author_name,
            is_root,
        } => {
            painter.circle_filled(center, NODE_RADIUS, color);
            painter.text(
                center + vec2(0.0, 1.0),
                Align2::CENTER_CENTER,
                initials(author_name),
                FontId::new(13.0, FontFamily::Name(fonts::BOLD.into())),
                Color32::WHITE,
            );
            if is_root {
                draw_root_cap(painter, center, color);
            }
        }
    }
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
mod tests {
    use super::*;

    fn edge(child: (usize, usize), parent: (usize, usize), lane: usize) -> Edge {
        Edge {
            child_row: child.0,
            child_lane: child.1,
            parent_row: parent.0,
            parent_lane: parent.1,
            lane,
            other_tree: false,
            from_work_in_progress: false,
        }
    }

    #[test]
    fn places_nodes_on_a_grid_of_lanes_and_rows() {
        assert_eq!(lane_x(0), PAD_LEFT + NODE_RADIUS);
        assert_eq!(lane_x(2) - lane_x(1), NODE_DIAMETER);
        assert_eq!(row_y(3) - row_y(2), ROW_HEIGHT);
        assert_eq!(row_y(0), ROW_HEIGHT / 2.0);
    }

    #[test]
    fn draws_an_edge_in_one_lane_straight_between_the_nodes() {
        let segments = edge_segments(&edge((1, 0), (4, 0), 0));
        assert_eq!(
            segments,
            [EdgeSegment::Line(
                pos2(lane_x(0), row_y(1) + NODE_RADIUS),
                pos2(lane_x(0), row_y(4) - NODE_RADIUS)
            )]
        );
    }

    #[test]
    fn leaves_a_merge_sideways_into_the_merged_parents_lane() {
        // Merge in lane 0, its second parent in lane 1
        let segments = edge_segments(&edge((0, 0), (3, 1), 1));
        assert_eq!(segments.len(), 3);
        assert_eq!(
            segments[0],
            EdgeSegment::Line(
                pos2(lane_x(0) + NODE_RADIUS, row_y(0)),
                pos2(lane_x(1) - NODE_RADIUS, row_y(0))
            )
        );
        assert_eq!(
            segments[2],
            EdgeSegment::Line(
                pos2(lane_x(1), row_y(0) + NODE_RADIUS),
                pos2(lane_x(1), row_y(3) - NODE_RADIUS)
            )
        );
    }

    #[test]
    fn ends_a_lane_sideways_into_its_branching_point() {
        // Branch tip in lane 2, forked from a commit in lane 0
        let segments = edge_segments(&edge((0, 2), (5, 0), 2));
        assert_eq!(segments.len(), 3);
        assert_eq!(
            segments[2],
            EdgeSegment::Line(
                pos2(lane_x(2) - NODE_RADIUS, row_y(5)),
                pos2(lane_x(0) + NODE_RADIUS, row_y(5))
            )
        );
    }

    #[test]
    fn makes_initials_from_the_first_two_words() {
        assert_eq!(initials("ada lovelace byron"), "AL");
        assert_eq!(initials("Linus"), "L");
        assert_eq!(initials(""), "");
    }

    #[test]
    fn rotates_the_lane_colors_every_seven_lanes() {
        assert_eq!(lane_color(0, true), lane_color(7, true));
        assert_ne!(lane_color(0, true), lane_color(1, true));
    }

    #[test]
    fn tells_the_working_tree_merges_and_roots_apart() {
        let commits = vec![
            Commit {
                parent_shas: vec!["a".into(), "b".into()],
                ..Commit::default()
            },
            Commit::default(),
        ];
        assert_eq!(node_kind(0, &commits), NodeKind::WorkingTree);
        assert_eq!(node_kind(1, &commits), NodeKind::Merge);
        assert_eq!(
            node_kind(2, &commits),
            NodeKind::Commit {
                author_name: "",
                is_root: true
            }
        );
    }
}
