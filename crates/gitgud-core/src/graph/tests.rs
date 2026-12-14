use super::*;

/// A log from `sha:parent1,parent2` entries, children first.
fn log(entries: &[&str]) -> Vec<Commit> {
    entries
        .iter()
        .map(|entry| {
            let (sha, parents) = entry.split_once(':').unwrap_or((entry, ""));
            Commit {
                sha: sha.to_string(),
                parent_shas: parents
                    .split(',')
                    .filter(|sha| !sha.is_empty())
                    .map(String::from)
                    .collect(),
                ..Commit::default()
            }
        })
        .collect()
}

fn lanes<'a>(log: &'a [Commit], layout: &GraphLayout) -> Vec<(&'a str, usize)> {
    log.iter()
        .zip(&layout.rows)
        .map(|(commit, row)| (commit.sha.as_str(), row.lane))
        .collect()
}

#[test]
fn keeps_a_linear_history_in_one_lane() {
    let commits = log(&["c:b", "b:a", "a"]);
    let layout = layout_graph(&commits, MainTip::Head(0));
    assert_eq!(lanes(&commits, &layout), [("c", 0), ("b", 0), ("a", 0)]);
}

#[test]
fn keeps_the_main_branch_on_the_left_even_when_another_branch_has_newer_commits() {
    //  f    feature, newer
    //  | m  main (HEAD)
    //  |/
    //  b
    let commits = log(&["f:b", "m:b", "b"]);
    let layout = layout_graph(&commits, MainTip::Head(1));
    assert_eq!(lanes(&commits, &layout), [("f", 1), ("m", 0), ("b", 0)]);
    // The feature lane ends sideways into b
    assert_eq!(
        layout
            .edges
            .iter()
            .find(|edge| edge.child_row == 0)
            .unwrap()
            .lane,
        1
    );
}

#[test]
fn extends_the_main_line_upwards_with_the_first_branch_built_on_head() {
    //  f2      built on HEAD (no work in progress above it): goes on straight
    //  f1
    //  | g1    also built on HEAD, but second
    //  | | x   unrelated tip
    //  |/  |
    //  m   |   HEAD
    //  |  /
    //  b
    let commits = log(&["f2:f1", "f1:m", "g1:m", "x:b", "m:b", "b"]);
    let layout = layout_graph(&commits, MainTip::Head(4));
    assert_eq!(
        lanes(&commits, &layout),
        [
            ("f2", 0),
            ("f1", 0),
            ("g1", 1),
            ("x", 2),
            ("m", 0),
            ("b", 0)
        ]
    );
}

#[test]
fn continues_the_leftmost_lane_on_a_branching_point() {
    let commits = log(&["x:b", "y:b", "b"]);
    let layout = layout_graph(&commits, MainTip::None);
    assert_eq!(lanes(&commits, &layout), [("x", 0), ("y", 1), ("b", 0)]);
}

#[test]
fn draws_a_merged_branch_in_its_own_lane_down_to_its_fork_point() {
    //  m      merge (HEAD)
    //  |\
    //  | f2
    //  | f1
    //  a |
    //  |/
    //  b
    let commits = log(&["m:a,f2", "f2:f1", "f1:b", "a:b", "b"]);
    let layout = layout_graph(&commits, MainTip::Head(0));
    assert_eq!(
        lanes(&commits, &layout),
        [("m", 0), ("f2", 1), ("f1", 1), ("a", 0), ("b", 0)]
    );
    let merge_edge = layout
        .edges
        .iter()
        .find(|edge| edge.child_row == 0 && edge.parent_row == 1)
        .unwrap();
    assert_eq!(merge_edge.lane, 1);
}

#[test]
fn lets_a_merge_take_the_lane_ending_on_it() {
    //  x         tip (lane 1)
    //  | m       HEAD (lane 0)
    //  |/
    //  b         ends lane 1 and merges z into it
    //  |\
    //  | z
    //  a
    let commits = log(&["x:b", "m:b", "b:a,z", "z:a", "a"]);
    let layout = layout_graph(&commits, MainTip::Head(1));
    assert_eq!(
        lanes(&commits, &layout),
        [("x", 1), ("m", 0), ("b", 0), ("z", 1), ("a", 0)]
    );
}

#[test]
fn shifts_the_tip_of_another_tree_drawn_right_below_a_root() {
    //  c       HEAD
    //  b       root
    //    y     other tree: not in b's lane, or it would look like b's parent
    //    x
    let commits = log(&["c:b", "b", "y:x", "x"]);
    let layout = layout_graph(&commits, MainTip::Head(0));
    assert_eq!(
        lanes(&commits, &layout),
        [("c", 0), ("b", 0), ("y", 1), ("x", 1)]
    );
}

#[test]
fn reuses_a_roots_lane_further_down() {
    //  c       HEAD
    //  b       root
    //    y
    //  z |     tip of a third tree, two rows below the root
    //    x
    let commits = log(&["c:b", "b", "y:x", "z", "x"]);
    let layout = layout_graph(&commits, MainTip::Head(0));
    assert_eq!(
        lanes(&commits, &layout),
        [("c", 0), ("b", 0), ("y", 1), ("z", 0), ("x", 1)]
    );
}

#[test]
fn marks_the_commits_and_edges_outside_heads_tree() {
    //  y       other tree, newer
    //  | c     HEAD
    //  | | f   branch forked from HEAD's tree: same tree
    //  | |/
    //  | b
    //  x
    let commits = log(&["y:x", "c:b", "f:b", "b", "x"]);
    let layout = layout_graph(&commits, MainTip::Head(1));
    let other_tree: Vec<bool> = layout.rows.iter().map(|row| row.other_tree).collect();
    assert_eq!(other_tree, [true, false, false, false, true]);
    let other_tree_edges: Vec<(usize, usize)> = layout
        .edges
        .iter()
        .filter(|edge| edge.other_tree)
        .map(|edge| (edge.child_row, edge.parent_row))
        .collect();
    assert_eq!(other_tree_edges, [(0, 4)]);
}

#[test]
fn ignores_parents_missing_from_the_log() {
    let commits = log(&["c:b", "b:missing"]);
    let layout = layout_graph(&commits, MainTip::Head(0));
    assert_eq!(lanes(&commits, &layout), [("c", 0), ("b", 0)]);
    assert_eq!(layout.edges.len(), 1);
}

#[test]
fn dashes_the_edges_of_the_work_in_progress() {
    let commits = log(&["wip:c", "c:b", "b"]);
    let layout = layout_graph(&commits, MainTip::WorkInProgress);
    let dashed: Vec<bool> = layout
        .edges
        .iter()
        .map(|edge| edge.from_work_in_progress)
        .collect();
    assert_eq!(dashed, [true, false]);
}

#[test]
fn finds_the_edges_crossing_rows() {
    //  m
    //  |\
    //  a |
    //  b |
    //  |/
    //  f
    let commits = log(&["m:a,f", "a:b", "b:f", "f"]);
    let layout = layout_graph(&commits, MainTip::Head(0));
    let crossing: Vec<(usize, usize)> = layout
        .edges_in_rows(2..3)
        .map(|edge| (edge.child_row, edge.parent_row))
        .collect();
    assert_eq!(crossing, [(0, 3), (1, 2), (2, 3)]);
}

#[test]
fn lays_out_the_log_with_the_work_in_progress_on_head_and_without() {
    let commits = log(&["f:m", "m:a", "a"]);
    let graphs = layout_log_graphs(&commits, Some("m"));

    assert_eq!(
        graphs.without_work_in_progress,
        layout_graph(&commits, MainTip::Head(1))
    );
    let with_work_in_progress = &graphs.with_work_in_progress;
    assert_eq!(with_work_in_progress.rows.len(), 4);
    let first_edge = with_work_in_progress.edges[0];
    assert!(first_edge.from_work_in_progress);
    assert_eq!((first_edge.child_row, first_edge.parent_row), (0, 2));
    assert!(graphs.fit(3));
    assert!(!graphs.fit(2));
}

#[test]
fn lays_out_a_work_in_progress_without_parent_when_head_is_out_of_the_log() {
    let commits = log(&["b:a", "a"]);
    let graphs = layout_log_graphs(&commits, Some("unknown"));
    assert_eq!(graphs.with_work_in_progress.rows.len(), 3);
    assert!(
        graphs
            .with_work_in_progress
            .edges
            .iter()
            .all(|edge| !edge.from_work_in_progress)
    );
    assert_eq!(
        graphs.without_work_in_progress,
        layout_graph(&commits, MainTip::None)
    );
}
