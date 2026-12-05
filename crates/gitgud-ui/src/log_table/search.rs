//! Search in the log: dims the commits that don't match, then steps through the matching ones.

use gitgud_git::commit::Commit;

/// Whether `commit`'s message, author or sha holds `query_lowercase`.
pub fn commit_matches(commit: &Commit, query_lowercase: &str) -> bool {
    commit.sha.contains(query_lowercase)
        || commit.summary.to_lowercase().contains(query_lowercase)
        || commit.body.to_lowercase().contains(query_lowercase)
        || commit.author.name.to_lowercase().contains(query_lowercase)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LogSearch {
    pub query: String,
    /// Rows of the matching commits, in order.
    pub matches: Vec<usize>,
    /// Index in `matches` of the match shown.
    pub current_match: Option<usize>,
}

impl LogSearch {
    /// Searches `commits`, drawn from row `first_commit_row` on, for `query`; the first match is the current one.
    pub fn search(&mut self, query: &str, commits: &[Commit], first_commit_row: usize) {
        self.query = query.to_string();
        let query_lowercase = query.to_lowercase();
        self.matches = if query.is_empty() {
            Vec::new()
        } else {
            commits
                .iter()
                .enumerate()
                .filter(|(_, commit)| commit_matches(commit, &query_lowercase))
                .map(|(index, _)| first_commit_row + index)
                .collect()
        };
        self.current_match = (!self.matches.is_empty()).then_some(0);
    }

    pub fn is_active(&self) -> bool {
        !self.query.is_empty()
    }

    /// Whether `row` is dimmed: a search is active and the row doesn't match.
    pub fn is_dimmed(&self, row: usize) -> bool {
        self.is_active() && self.matches.binary_search(&row).is_err()
    }

    /// The row of the next (`step` 1) or previous (`step` -1) match, wrapping around. The first call gives the match
    /// scrolled to while typing, unless it's already selected.
    pub fn go_to_match(
        &mut self,
        step: isize,
        is_selected: impl Fn(usize) -> bool,
    ) -> Option<usize> {
        let current = self.current_match?;
        let count = self.matches.len() as isize;
        let current = if is_selected(self.matches[current]) {
            (current as isize + step).rem_euclid(count) as usize
        } else {
            current
        };
        self.current_match = Some(current);
        Some(self.matches[current])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitgud_git::commit::CommitIdentity;

    fn commit(sha: &str, summary: &str, author_name: &str) -> Commit {
        Commit {
            sha: sha.to_string(),
            summary: summary.to_string(),
            author: CommitIdentity {
                name: author_name.to_string(),
                ..CommitIdentity::default()
            },
            ..Commit::default()
        }
    }

    fn log() -> Vec<Commit> {
        vec![
            commit("aaa111", "Fix the graph", "Alice"),
            commit("bbb222", "Add search", "Bob"),
            commit("ccc333", "Refactor graph lanes", "Carol"),
        ]
    }

    #[test]
    fn matches_the_message_author_and_sha_ignoring_case() {
        let commit = commit("abc123", "Fix the Graph", "Alice Martin");
        assert!(commit_matches(&commit, "graph"));
        assert!(commit_matches(&commit, "martin"));
        assert!(commit_matches(&commit, "c12"));
        assert!(!commit_matches(&commit, "search"));
    }

    #[test]
    fn finds_the_matching_rows_after_the_first_commit_row() {
        let mut search = LogSearch::default();
        search.search("GRAPH", &log(), 1);
        assert_eq!(search.matches, [1, 3]);
        assert_eq!(search.current_match, Some(0));
        assert!(search.is_dimmed(2));
        assert!(!search.is_dimmed(3));
    }

    #[test]
    fn clears_the_matches_with_an_empty_query() {
        let mut search = LogSearch::default();
        search.search("graph", &log(), 1);
        search.search("", &log(), 1);
        assert!(search.matches.is_empty());
        assert_eq!(search.current_match, None);
        assert!(!search.is_dimmed(2));
    }

    #[test]
    fn selects_the_shown_match_first_then_steps_through_wrapping_around() {
        let mut search = LogSearch::default();
        search.search("graph", &log(), 1);
        let mut selected_row = None;
        let mut go = |search: &mut LogSearch, step| {
            let row = search.go_to_match(step, |row| selected_row == Some(row));
            selected_row = row;
            row
        };
        assert_eq!(go(&mut search, 1), Some(1));
        assert_eq!(go(&mut search, 1), Some(3));
        assert_eq!(go(&mut search, 1), Some(1));
        assert_eq!(go(&mut search, -1), Some(3));
    }

    #[test]
    fn goes_nowhere_without_matches() {
        let mut search = LogSearch::default();
        search.search("nothing", &log(), 1);
        assert_eq!(search.go_to_match(1, |_| false), None);
    }
}
