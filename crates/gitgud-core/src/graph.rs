//! Lays out the commit graph: a lane per commit and the lane each parent → child edge runs in.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use gitgud_git::commit::Commit;

/// The commit drawn straight in lane 0, from the top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MainTip {
    None,
    /// The checked out commit, at this row.
    Head(usize),
    /// Row 0 is the work in progress, a commit whose parent is HEAD; its edges are drawn dashed.
    WorkInProgress,
}

/// Where a commit is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GraphRow {
    pub lane: usize,
    /// Outside the main tip's tree: an unrelated history, drawn faded.
    pub other_tree: bool,
}

/// A parent → child line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Edge {
    pub child_row: usize,
    pub child_lane: usize,
    pub parent_row: usize,
    pub parent_lane: usize,
    /// The lane the edge runs vertically in.
    pub lane: usize,
    pub other_tree: bool,
    pub from_work_in_progress: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct GraphLayout {
    /// One per log row.
    pub rows: Vec<GraphRow>,
    /// Sorted by child row.
    pub edges: Vec<Edge>,
    pub lane_count: usize,
}

impl GraphLayout {
    /// The edges crossing `rows`.
    pub fn edges_in_rows(&self, rows: Range<usize>) -> impl Iterator<Item = &Edge> {
        let end = self.edges.partition_point(|edge| edge.child_row < rows.end);
        self.edges[..end]
            .iter()
            .filter(move |edge| edge.parent_row >= rows.start)
    }
}

/// Assigns a lane to every commit of a log sorted children first (`git log --date-order`), and the lane every
/// parent → child edge is drawn in.
pub fn layout_graph(log: &[Commit], main_tip: MainTip) -> GraphLayout {
    let row_by_sha: HashMap<&str, usize> = log
        .iter()
        .enumerate()
        .map(|(row, commit)| (commit.sha.as_str(), row))
        .collect();
    let in_log = |sha: &str| row_by_sha.contains_key(sha);
    let main_tip_row = match main_tip {
        MainTip::None => None,
        MainTip::Head(row) => Some(row),
        MainTip::WorkInProgress => Some(0),
    }
    .filter(|&row| row < log.len());

    // Lanes, left to right: each waits for one commit (the parent of the commit drawn above in it)
    let mut lanes: Vec<Option<&str>> = Vec::new();
    // Row from which a lane freed by a root can be taken again
    let mut lane_free_from_row: Vec<usize> = Vec::new();

    // Lane 0 is kept, from the top, for the main tip's first-parent chain, drawn straight on the left even when
    // other branches have newer commits
    if let Some(row) = main_tip_row {
        lanes.push(Some(log[row].sha.as_str()));
        lane_free_from_row.push(0);
    }
    let mut main_lane_untouched = main_tip_row.is_some();

    let first_parent_chain_leads_to = |row: usize, target_row: usize| {
        let mut current = Some(row);
        while let Some(row) = current {
            if row == target_row {
                return true;
            }
            current = log[row]
                .parent_shas
                .first()
                .and_then(|sha| row_by_sha.get(sha.as_str()).copied());
        }
        false
    };

    let mut rows = Vec::with_capacity(log.len());
    // Lane of every parent → child edge, keyed by (child row, parent row)
    let mut edge_lanes: HashMap<(usize, usize), usize> = HashMap::new();

    for (row, commit) in log.iter().enumerate() {
        let lanes_waiting: Vec<usize> = (0..lanes.len())
            .filter(|&lane| lanes[lane] == Some(commit.sha.as_str()))
            .collect();
        // The topmost branch built on the main tip extends the main line upwards instead of being pushed aside
        let extends_main = lanes_waiting.is_empty()
            && main_lane_untouched
            && main_tip_row.is_some_and(|tip_row| first_parent_chain_leads_to(row, tip_row));
        // A commit takes the leftmost lane waiting for it, so the branch on the left keeps going straight; a branch
        // tip takes the leftmost free lane
        let lane = if extends_main {
            0
        } else if let Some(&lane) = lanes_waiting.first() {
            lane
        } else {
            take_free_lane(&mut lanes, &mut lane_free_from_row, row, &commit.sha)
        };
        if lane == 0 {
            main_lane_untouched = false;
        }
        // The other lanes waiting for it end here (branching point)
        for &waiting in lanes_waiting.iter().skip(1) {
            lanes[waiting] = None;
        }
        rows.push(GraphRow {
            lane,
            other_tree: false,
        });

        // The lane then waits for the first parent, so a first-parent chain stays in one lane
        let mut parents_in_log = commit
            .parent_shas
            .iter()
            .map(String::as_str)
            .filter(|sha| in_log(sha));
        let mut merged_parents: Vec<&str> = Vec::new();
        match parents_in_log.next() {
            Some(first) if commit.parent_shas.first().map(String::as_str) == Some(first) => {
                lanes[lane] = Some(first);
                edge_lanes.insert((row, row_by_sha[first]), lane);
            }
            // The first parent is out of the log: every parent is a merged one
            Some(first) => {
                lanes[lane] = None;
                merged_parents.push(first);
            }
            // A root's lane isn't reused on the next row, so the tip of another tree right below doesn't look like it
            // continues it
            None => {
                lanes[lane] = None;
                lane_free_from_row[lane] = row + 2;
            }
        }
        merged_parents.extend(parents_in_log);

        // Merged parents wait in the lane already waiting for them, or in a new one
        for parent in merged_parents {
            let parent_lane = match lanes.iter().position(|&awaited| awaited == Some(parent)) {
                Some(waiting) => waiting,
                None => take_free_lane(&mut lanes, &mut lane_free_from_row, row, parent),
            };
            edge_lanes.insert((row, row_by_sha[parent]), parent_lane);
        }
    }

    if let Some(tip_row) = main_tip_row {
        let tree = tree_of(tip_row, log, &row_by_sha);
        for (row, graph_row) in rows.iter_mut().enumerate() {
            graph_row.other_tree = !tree.contains(&row);
        }
    }

    let edges: Vec<Edge> = log
        .iter()
        .enumerate()
        .flat_map(|(child_row, child)| {
            let rows = &rows;
            let row_by_sha = &row_by_sha;
            let edge_lanes = &edge_lanes;
            child
                .parent_shas
                .iter()
                .filter_map(move |sha| row_by_sha.get(sha.as_str()).copied())
                .map(move |parent_row| Edge {
                    child_row,
                    child_lane: rows[child_row].lane,
                    parent_row,
                    parent_lane: rows[parent_row].lane,
                    lane: edge_lanes[&(child_row, parent_row)],
                    other_tree: rows[child_row].other_tree,
                    from_work_in_progress: main_tip == MainTip::WorkInProgress && child_row == 0,
                })
        })
        .collect();

    let lane_count = rows
        .iter()
        .map(|row| row.lane + 1)
        .chain([lanes.len(), 1])
        .max()
        .unwrap_or(1);

    GraphLayout {
        rows,
        edges,
        lane_count,
    }
}

/// Makes the leftmost free lane, or a new one, wait for `sha`.
fn take_free_lane<'a>(
    lanes: &mut Vec<Option<&'a str>>,
    lane_free_from_row: &mut Vec<usize>,
    row: usize,
    sha: &'a str,
) -> usize {
    let free =
        (0..lanes.len()).find(|&lane| lanes[lane].is_none() && lane_free_from_row[lane] <= row);
    let lane = free.unwrap_or_else(|| {
        lanes.push(None);
        lane_free_from_row.push(0);
        lanes.len() - 1
    });
    lanes[lane] = Some(sha);
    lane
}

/// Rows of the commits linked to `row` through parents and children: its tree.
fn tree_of(row: usize, log: &[Commit], row_by_sha: &HashMap<&str, usize>) -> HashSet<usize> {
    let mut linked: Vec<Vec<usize>> = vec![Vec::new(); log.len()];
    for (child_row, child) in log.iter().enumerate() {
        for parent_row in child
            .parent_shas
            .iter()
            .filter_map(|sha| row_by_sha.get(sha.as_str()).copied())
        {
            linked[child_row].push(parent_row);
            linked[parent_row].push(child_row);
        }
    }

    let mut tree = HashSet::from([row]);
    let mut to_visit = vec![row];
    while let Some(row) = to_visit.pop() {
        for &linked_row in &linked[row] {
            if tree.insert(linked_row) {
                to_visit.push(linked_row);
            }
        }
    }
    tree
}

#[cfg(test)]
mod tests {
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
}
