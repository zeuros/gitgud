//! Search in the log: dims the commits that don't match, then steps through the matching ones.

use gitgud_core::log_search::text_matches;
use gitgud_git::commit::Commit;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LogSearch {
    pub query: String,
    /// Rows of the matching commits, in order.
    pub matches: Vec<usize>,
    /// Index in `matches` of the match shown.
    pub current_match: Option<usize>,
}

impl LogSearch {
    /// Searches `commits` (with their `search_texts`), drawn from row `first_commit_row` on, for `query`; the first
    /// match is the current one.
    pub fn search(
        &mut self,
        query: &str,
        commits: &[Commit],
        search_texts: &[String],
        first_commit_row: usize,
    ) {
        self.query = query.to_string();
        let query_lowercase = query.to_lowercase();
        self.matches = if query.is_empty() {
            Vec::new()
        } else {
            commits
                .iter()
                .zip(search_texts)
                .enumerate()
                .filter(|(_, (commit, text))| text_matches(&commit.sha, text, &query_lowercase))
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
mod tests;
