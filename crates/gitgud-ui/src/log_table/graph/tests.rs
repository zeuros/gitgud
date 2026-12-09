use gitgud_git::commit::CommitIdentity;

use super::*;
use crate::theme::DARK;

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
    assert_eq!(lane_color(0, DARK.lane_base), lane_color(7, DARK.lane_base));
    assert_ne!(lane_color(0, DARK.lane_base), lane_color(1, DARK.lane_base));
}

#[test]
fn tells_the_working_tree_stashes_merges_and_roots_apart() {
    let commits = [
        Commit {
            parent_shas: vec!["a".into(), "b".into()],
            ..Commit::default()
        },
        Commit::default(),
    ];
    assert_eq!(node_kind(None, false), NodeKind::WorkingTree);
    assert_eq!(node_kind(commits.first(), false), NodeKind::Merge);
    assert_eq!(node_kind(commits.get(1), true), NodeKind::Stash);
    assert_eq!(
        node_kind(commits.get(1), false),
        NodeKind::Commit {
            author: &CommitIdentity::default(),
            is_root: true
        }
    );
}
