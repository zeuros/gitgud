use super::*;

fn found(sha: &str, committer_date_seconds: i64) -> FoundCommit {
    FoundCommit {
        sha: sha.to_string(),
        committer_date_seconds,
    }
}

#[test]
fn keeps_the_matches_the_log_did_not_load() {
    let matches = older_than_loaded(
        vec![found("new", 3), found("old", 2), found("older", 1)],
        |sha| sha == "new",
    );
    assert_eq!(matches, [found("old", 2), found("older", 1)]);
}

#[test]
fn keeps_at_most_the_limit() {
    let many = (0..OLDER_MATCH_LIMIT + 5).map(|index| found(&index.to_string(), 0));
    assert_eq!(
        older_than_loaded(many.collect(), |_| false).len(),
        OLDER_MATCH_LIMIT
    );
}

#[test]
fn labels_the_count_with_a_plus_at_the_limit() {
    assert_eq!(older_matches_label(1), "1 older match");
    assert_eq!(older_matches_label(3), "3 older matches");
    assert_eq!(older_matches_label(OLDER_MATCH_LIMIT), "200+ older matches");
}
