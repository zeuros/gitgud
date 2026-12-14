use super::*;
use gitgud_git::commit::CommitIdentity;

fn commit(sha: &str, summary: &str, body: &str, author_name: &str) -> Commit {
    Commit {
        sha: sha.to_string(),
        summary: summary.to_string(),
        body: body.to_string(),
        author: CommitIdentity {
            name: author_name.to_string(),
            ..CommitIdentity::default()
        },
        ..Commit::default()
    }
}

#[test]
fn matches_the_message_author_and_sha_ignoring_case() {
    let commit = commit("abc123", "Fix the Graph", "Lanes Kept", "Alice Martin");
    let text = search_text(&commit);
    assert!(text_matches(&commit.sha, &text, "graph"));
    assert!(text_matches(&commit.sha, &text, "lanes kept"));
    assert!(text_matches(&commit.sha, &text, "martin"));
    assert!(text_matches(&commit.sha, &text, "c12"));
    assert!(!text_matches(&commit.sha, &text, "search"));
}

#[test]
fn a_query_does_not_span_two_fields() {
    let commit = commit("abc123", "Fix", "graph", "Alice");
    let text = search_text(&commit);
    assert!(!text_matches(&commit.sha, &text, "fixgraph"));
    assert!(!text_matches(&commit.sha, &text, "graphalice"));
}

#[test]
fn search_texts_follow_the_log() {
    let commits = [commit("a", "One", "", "Al"), commit("b", "Two", "", "Bo")];
    assert_eq!(search_texts(&commits), ["one\0\0al", "two\0\0bo"]);
}
