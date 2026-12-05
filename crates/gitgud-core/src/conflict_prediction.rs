//! Which files would conflict when merging two commits, without touching the repository (git 2.38+).

use std::collections::HashMap;

use gitgud_git::{Git, shell_pool};

/// Files listed in a warning's tooltip; the rest are counted.
const MAX_LISTED_FILES: usize = 12;

/// Parses `git merge-tree --write-tree --name-only --no-messages`: the merged tree's id, then the conflicted paths.
/// git exits 1 when the merge conflicts, 0 when it is clean; anything else, it couldn't tell.
pub fn parse_merge_tree_conflicts(status: Option<i32>, stdout: &str) -> Vec<String> {
    if status != Some(1) {
        return Vec::new();
    }
    let mut paths: Vec<String> = Vec::new();
    for path in stdout.lines().skip(1).filter(|line| !line.is_empty()) {
        if !paths.iter().any(|seen| seen == path) {
            paths.push(path.to_string());
        }
    }
    paths
}

/// The paths that would conflict when merging `theirs` into `ours`; none when git can't tell.
pub fn predict_conflicts(git: &Git, ours: &str, theirs: &str) -> Vec<String> {
    // Run without `Git::run`, which reports a conflicting merge's exit 1 as an error without its output.
    let args = [
        "merge-tree",
        "--write-tree",
        "--name-only",
        "--no-messages",
        ours,
        theirs,
    ];
    match shell_pool::run(git.cwd(), &git.bin, &args) {
        Ok(output) => {
            parse_merge_tree_conflicts(output.status, &String::from_utf8_lossy(&output.stdout))
        }
        Err(_) => Vec::new(),
    }
}

/// Predictions by pair of commits: those never change.
#[derive(Debug, Default)]
pub struct ConflictPredictions {
    conflicts_by_pair: HashMap<(String, String), Vec<String>>,
}

impl ConflictPredictions {
    /// The conflicted paths when merging these commits, `None` when not predicted yet.
    pub fn conflicts_between(&self, ours: &str, theirs: &str) -> Option<&[String]> {
        self.conflicts_by_pair
            .get(&(ours.to_string(), theirs.to_string()))
            .map(Vec::as_slice)
    }

    /// Predicts the merge of these commits unless already known; `None` when there's nothing to merge.
    pub fn predict(&mut self, git: &Git, ours: &str, theirs: &str) -> Option<&[String]> {
        if ours.is_empty() || theirs.is_empty() || ours == theirs {
            return None;
        }
        let conflicts = self
            .conflicts_by_pair
            .entry((ours.to_string(), theirs.to_string()))
            .or_insert_with(|| predict_conflicts(git, ours, theirs));
        Some(conflicts.as_slice())
    }
}

/// A merge / rebase menu item's label and tooltip, when its commits are known to conflict.
#[derive(Clone, Debug, PartialEq)]
pub struct ConflictWarning {
    pub label: String,
    /// One file per line.
    pub tooltip: String,
}

pub fn conflict_warning(label: &str, conflicts: Option<&[String]>) -> Option<ConflictWarning> {
    let conflicts = conflicts.filter(|conflicts| !conflicts.is_empty())?;
    let plural = if conflicts.len() > 1 { "s" } else { "" };
    let listed = &conflicts[..conflicts.len().min(MAX_LISTED_FILES)];
    let more_count = conflicts.len() - listed.len();
    let mut tooltip_lines = listed.to_vec();
    if more_count > 0 {
        tooltip_lines.push(format!("… and {more_count} more"));
    }
    Some(ConflictWarning {
        label: format!("{label} ({} conflicting file{plural})", conflicts.len()),
        tooltip: tooltip_lines.join("\n"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_repo::TestRepo;

    fn strings(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|line| line.to_string()).collect()
    }

    #[test]
    fn reads_conflicted_paths_once_each() {
        assert_eq!(
            parse_merge_tree_conflicts(Some(1), "abc123\nsrc/a.ts\nsrc/a.ts\nb.txt\n"),
            strings(&["src/a.ts", "b.txt"])
        );
    }

    #[test]
    fn reports_nothing_for_a_clean_merge_or_when_git_failed() {
        assert!(parse_merge_tree_conflicts(Some(0), "abc123\n").is_empty());
        assert!(parse_merge_tree_conflicts(Some(129), "").is_empty());
        assert!(parse_merge_tree_conflicts(None, "abc123\na\n").is_empty());
    }

    #[test]
    fn warns_only_when_there_are_conflicts() {
        assert_eq!(conflict_warning("Merge a into b", Some(&[])), None);
        assert_eq!(conflict_warning("Merge a into b", None), None);
        assert_eq!(
            conflict_warning("Merge a into b", Some(&strings(&["x", "y"]))),
            Some(ConflictWarning {
                label: "Merge a into b (2 conflicting files)".into(),
                tooltip: "x\ny".into(),
            })
        );
    }

    #[test]
    fn counts_the_files_past_the_listed_ones() {
        let conflicts: Vec<String> = (0..14).map(|index| index.to_string()).collect();
        let warning = conflict_warning("Rebase", Some(&conflicts)).unwrap();
        assert_eq!(warning.label, "Rebase (14 conflicting files)");
        assert_eq!(warning.tooltip.lines().count(), MAX_LISTED_FILES + 1);
        assert!(warning.tooltip.ends_with("11\n… and 2 more"));
        assert_eq!(
            conflict_warning("Merge", Some(&strings(&["x"])))
                .unwrap()
                .label,
            "Merge (1 conflicting file)"
        );
    }

    #[test]
    fn predicts_a_real_conflict_without_touching_the_repository() {
        let repo = TestRepo::new();
        repo.run(&["branch", "other"]);
        let ours = repo.commit("a", "ours", "ours");
        repo.run(&["checkout", "-q", "other"]);
        let theirs = repo.commit("a", "theirs", "theirs");
        let clean = repo.commit("c", "c", "add c");
        let git = repo.git();

        let mut predictions = ConflictPredictions::default();
        assert_eq!(predictions.conflicts_between(&ours, &theirs), None);
        assert_eq!(
            predictions.predict(&git, &ours, &theirs),
            Some(strings(&["a"]).as_slice())
        );
        assert_eq!(
            predictions.conflicts_between(&ours, &theirs),
            Some(strings(&["a"]).as_slice())
        );
        assert_eq!(predictions.predict(&git, &theirs, &clean), Some(&[][..]));
        assert_eq!(predictions.predict(&git, &ours, &ours), None);
        assert_eq!(repo.head(), clean);
        assert_eq!(repo.run(&["status", "--porcelain"]), "");
    }
}
