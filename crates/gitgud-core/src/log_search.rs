//! The log's search: each commit's text lowercased once, when the log loads, then matched against queries.

use gitgud_git::commit::Commit;

/// `commit`'s message and author lowercased, separated by NUL so a query can't span two of them.
pub fn search_text(commit: &Commit) -> String {
    format!(
        "{}\0{}\0{}",
        commit.summary, commit.body, commit.author.name
    )
    .to_lowercase()
}

pub fn search_texts(commits: &[Commit]) -> Vec<String> {
    commits.iter().map(search_text).collect()
}

/// Whether a commit's sha or search text holds `query_lowercase`.
pub fn text_matches(sha: &str, search_text: &str, query_lowercase: &str) -> bool {
    sha.contains(query_lowercase) || search_text.contains(query_lowercase)
}

#[cfg(test)]
mod tests;
