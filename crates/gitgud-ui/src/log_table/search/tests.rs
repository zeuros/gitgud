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
