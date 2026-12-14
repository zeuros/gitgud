//! Lays out the commit graph: a lane per commit and the lane each parent → child edge runs in.
//! The log's two graphs, with and without the working tree's row, are laid out on the worker that loads it.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use gitgud_git::commit::Commit;

use crate::repos::INDEX_ROW_SHA;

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

/// The log's graph with the working tree's row on top (shown when it has changes) and without.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LogGraphs {
    pub with_work_in_progress: GraphLayout,
    pub without_work_in_progress: GraphLayout,
}

impl LogGraphs {
    pub fn get(&self, work_in_progress: bool) -> &GraphLayout {
        if work_in_progress {
            &self.with_work_in_progress
        } else {
            &self.without_work_in_progress
        }
    }

    /// Whether these graphs were laid out for a log of `commit_count` commits.
    pub fn fit(&self, commit_count: usize) -> bool {
        self.without_work_in_progress.rows.len() == commit_count
            && self.with_work_in_progress.rows.len() == commit_count + 1
    }
}

/// Lays out `logs` with the checked out commit `head_sha`, with the working tree's row (a commit whose parent is HEAD)
/// and without.
pub fn layout_log_graphs(logs: &[Commit], head_sha: Option<&str>) -> LogGraphs {
    let head_row = head_sha.and_then(|sha| logs.iter().position(|commit| commit.sha == sha));
    let work_in_progress = Commit {
        sha: INDEX_ROW_SHA.to_string(),
        parent_shas: head_row
            .map(|row| logs[row].sha.clone())
            .into_iter()
            .collect(),
        ..Commit::default()
    };
    let with_work_in_progress: Vec<Commit> = std::iter::once(work_in_progress)
        .chain(logs.iter().map(|commit| Commit {
            sha: commit.sha.clone(),
            parent_shas: commit.parent_shas.clone(),
            ..Commit::default()
        }))
        .collect();
    LogGraphs {
        with_work_in_progress: layout_graph(&with_work_in_progress, MainTip::WorkInProgress),
        without_work_in_progress: layout_graph(logs, head_row.map_or(MainTip::None, MainTip::Head)),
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
mod tests;
