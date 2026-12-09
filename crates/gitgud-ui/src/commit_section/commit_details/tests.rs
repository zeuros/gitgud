use super::*;

fn commit(sha: &str, email: &str, name: &str, date_seconds: i64) -> Commit {
    Commit {
        sha: sha.to_string(),
        author: CommitIdentity {
            name: name.to_string(),
            email: email.to_string(),
            date_seconds,
            timezone_offset_minutes: 0,
        },
        ..Commit::default()
    }
}

#[test]
fn formats_dates_as_2x() {
    // 2026-03-05T14:07:00Z
    assert_eq!(
        format_date(1_772_719_620, &TimeZone::UTC),
        "5/3/2026 @ 14:07"
    );
}

#[test]
fn rounds_durations() {
    assert_eq!(duration_text(20), "");
    assert_eq!(duration_text(12 * 60), "12 min");
    assert_eq!(duration_text(5 * 3600 + 20 * 60), "5 h");
    assert_eq!(duration_text(47 * 3600), "47 h");
    assert_eq!(duration_text(3 * 24 * 3600), "3 days");
}

#[test]
fn counts_authors_most_prolific_first() {
    let commits = [
        commit("a", "ada@x", "Ada", 0),
        commit("b", "grace@x", "Grace", 0),
        commit("c", "grace@x", "Grace", 0),
    ];
    let commit_refs: Vec<&Commit> = commits.iter().collect();
    let authors = authors(&commit_refs);
    let counts: Vec<(&str, usize)> = authors
        .iter()
        .map(|author| (author.identity.name.as_str(), author.commit_count))
        .collect();
    assert_eq!(counts, [("Grace", 2), ("Ada", 1)]);
}

#[test]
fn names_two_authors_then_counts_the_others() {
    let commits = [
        commit("a", "a@x", "Ada", 0),
        commit("b", "b@x", "Grace", 0),
        commit("c", "c@x", "Linus", 0),
        commit("d", "d@x", "Ken", 0),
    ];
    let commit_refs: Vec<&Commit> = commits.iter().collect();
    assert_eq!(author_names(&authors(&commit_refs)), "Ada, Grace +2 others");
    assert_eq!(
        author_names(&authors(&commit_refs[..3])),
        "Ada, Grace +1 other"
    );
    assert_eq!(author_names(&authors(&commit_refs[..1])), "Ada");
}

#[test]
fn places_commits_on_their_time_span() {
    let commits = [
        commit("a", "", "", 200),
        commit("b", "", "", 100),
        commit("c", "", "", 150),
    ];
    let commit_refs: Vec<&Commit> = commits.iter().collect();
    assert_eq!(timeline_positions(&commit_refs), [1.0, 0.0, 0.5]);
    let same_date = [commit("a", "", "", 100), commit("b", "", "", 100)];
    let same_date_refs: Vec<&Commit> = same_date.iter().collect();
    assert_eq!(timeline_positions(&same_date_refs), [0.5, 0.5]);
}
