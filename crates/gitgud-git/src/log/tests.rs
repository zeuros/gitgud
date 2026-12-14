use super::*;
use crate::commit::Trailer;
use crate::test_repo::TestRepo;

fn commit(sha: &str, parent_shas: &[&str]) -> Commit {
    Commit {
        sha: sha.into(),
        parent_shas: parent_shas.iter().map(|sha| sha.to_string()).collect(),
        ..Commit::default()
    }
}

fn shas(shas: &[&str]) -> Vec<String> {
    shas.iter().map(|sha| sha.to_string()).collect()
}

// a ← b ← c ← d (main)
//      ↖ e ← f (feature)
fn branched_log() -> Vec<Commit> {
    vec![
        commit("d", &["c"]),
        commit("f", &["e"]),
        commit("c", &["b"]),
        commit("e", &["b"]),
        commit("b", &["a"]),
        commit("a", &[]),
    ]
}

#[test]
fn counts_commits_ahead_of_an_ancestor() {
    assert_eq!(
        count_commits_not_in("d", "b", &IndexedLog::new(&branched_log())),
        2
    );
}

#[test]
fn counts_none_when_sha_is_an_ancestor() {
    assert_eq!(
        count_commits_not_in("b", "d", &IndexedLog::new(&branched_log())),
        0
    );
}

#[test]
fn counts_each_side_of_diverged_branches() {
    assert_eq!(
        count_commits_not_in("d", "f", &IndexedLog::new(&branched_log())),
        2
    );
    assert_eq!(
        count_commits_not_in("f", "d", &IndexedLog::new(&branched_log())),
        2
    );
}

#[test]
fn counts_none_for_the_same_sha() {
    assert_eq!(
        count_commits_not_in("d", "d", &IndexedLog::new(&branched_log())),
        0
    );
}

#[test]
fn finds_ancestors() {
    let log = branched_log();
    assert!(is_ancestor("a", "f", &IndexedLog::new(&log)));
    assert!(!is_ancestor("c", "f", &IndexedLog::new(&log)));
    assert!(!is_ancestor("d", "d", &IndexedLog::new(&log)));
}

#[test]
fn commits_outside_the_loaded_log_are_unrelated() {
    let commits = branched_log();
    let log = IndexedLog::new(&commits);
    assert!(!is_ancestor("x", "d", &log));
    assert!(!is_ancestor("a", "x", &log));
    assert_eq!(count_commits_not_in("d", "x", &log), 4);
    assert_eq!(count_commits_not_in("x", "d", &log), 0);
}

#[test]
fn pluralizes_commit_counts() {
    assert_eq!(commit_count(1), "1 commit");
    assert_eq!(commit_count(3), "3 commits");
}

// Author date in seconds identifies a commit across rewrites.
fn entry(sha: &str, author_date_seconds: i64, parent_shas: &[&str], summary: &str) -> Commit {
    Commit {
        summary: summary.into(),
        author: CommitIdentity {
            email: "me@x".into(),
            date_seconds: author_date_seconds,
            ..CommitIdentity::default()
        },
        ..commit(sha, parent_shas)
    }
}

fn index_row(parent_sha: &str) -> Commit {
    commit("index", &[parent_sha])
}

// a ← b ← c ← d (main), b ← e ← f (feature)
struct Rows {
    a: Commit,
    b: Commit,
    c: Commit,
    d: Commit,
    e: Commit,
    f: Commit,
}

fn rows() -> Rows {
    Rows {
        a: entry("a", 1, &[], "a"),
        b: entry("b", 2, &["a"], "b"),
        c: entry("c", 3, &["b"], "c"),
        d: entry("d", 4, &["c"], "d"),
        e: entry("e", 5, &["b"], "e"),
        f: entry("f", 6, &["e"], "f"),
    }
}

fn previous_log() -> Vec<Commit> {
    let Rows { a, b, c, d, e, f } = rows();
    vec![d, f, c, e, b, a]
}

#[test]
fn keeps_a_selection_still_in_the_log() {
    assert_eq!(
        follow_selection(&shas(&["c"]), &previous_log(), &previous_log()),
        shas(&["c"])
    );
}

#[test]
fn selects_the_parent_of_a_dropped_commit() {
    let Rows { a, b, e, f, .. } = rows();
    let log = [entry("d2", 4, &["b"], "d2"), f, e, b, a];
    assert_eq!(
        follow_selection(&shas(&["c"]), &previous_log(), &log),
        shas(&["b"])
    );
}

#[test]
fn selects_the_start_commit_of_a_deleted_branch() {
    let Rows { a, b, c, d, .. } = rows();
    assert_eq!(
        follow_selection(&shas(&["f"]), &previous_log(), &[d, c, b, a]),
        shas(&["b"])
    );
}

#[test]
fn follows_a_reworded_commit() {
    let Rows { a, b, e, f, .. } = rows();
    let log = [
        entry("d2", 4, &["c2"], "d2"),
        entry("c2", 3, &["b"], "reworded"),
        f,
        e,
        b,
        a,
    ];
    assert_eq!(
        follow_selection(&shas(&["c"]), &previous_log(), &log),
        shas(&["c2"])
    );
}

#[test]
fn prefers_the_rewritten_commit_with_the_same_summary() {
    let Rows { a, b, .. } = rows();
    let log = [
        entry("x", 3, &["c2"], "other"),
        entry("c2", 3, &["b"], "c"),
        b,
        a,
    ];
    assert_eq!(
        follow_selection(&shas(&["c"]), &previous_log(), &log),
        shas(&["c2"])
    );
}

#[test]
fn selects_the_squash_result_of_a_commit_squashed_into_its_parent() {
    let Rows { a, b, e, f, .. } = rows();
    let log = [entry("cd", 3, &["b"], "c"), f, e, b, a];
    assert_eq!(
        follow_selection(&shas(&["d"]), &previous_log(), &log),
        shas(&["cd"])
    );
}

#[test]
fn selects_the_commit_on_the_same_row_when_the_walk_leaves_the_loaded_log() {
    let Rows { b, c, d, .. } = rows();
    let previous = [d.clone(), entry("z", 9, &["y"], "z"), c.clone()];
    assert_eq!(
        follow_selection(&shas(&["z"]), &previous, &[d, c, b]),
        shas(&["c"])
    );
}

#[test]
fn clamps_that_row_to_the_end_of_the_log() {
    let Rows { b, c, d, .. } = rows();
    let previous = [d.clone(), c.clone(), b, entry("z", 9, &["y"], "z")];
    assert_eq!(
        follow_selection(&shas(&["z"]), &previous, &[d, c]),
        shas(&["c"])
    );
}

#[test]
fn selects_the_top_row_when_nothing_is_selected() {
    assert_eq!(follow_selection(&[], &[], &previous_log()), shas(&["d"]));
}

#[test]
fn maps_each_commit_of_a_multi_selection_and_removes_duplicates() {
    let Rows { a, b, e, .. } = rows();
    assert_eq!(
        follow_selection(&shas(&["c", "d", "e"]), &previous_log(), &[b, a, e]),
        shas(&["b", "e"])
    );
}

#[test]
fn keeps_the_index_row_while_shown_and_selects_its_parent_once_gone() {
    let with_index: Vec<Commit> = [index_row("d")].into_iter().chain(previous_log()).collect();
    assert_eq!(
        follow_selection(&shas(&["index"]), &with_index, &with_index),
        shas(&["index"])
    );
    assert_eq!(
        follow_selection(&shas(&["index"]), &with_index, &previous_log()),
        shas(&["d"])
    );
}

#[test]
fn leaves_the_selection_alone_while_the_log_is_empty() {
    assert_eq!(
        follow_selection(&shas(&["c"]), &previous_log(), &[]),
        shas(&["c"])
    );
}

#[test]
fn parses_log_records_keeping_empty_fields() {
    let record = |sha: &str, body: &str, refs: &str, parents: &str| {
        [
            sha,
            "abcdef0",
            "Summary",
            body,
            refs,
            "refs/heads/main",
            "Ada <ada@x> 1700000000 +0100",
            "Bob <bob@x> 1700000100 -0200",
            parents,
            "Signed-off-by: Ada <ada@x>\n",
        ]
        .join("\0")
    };
    let output = format!(
        "{}\0{}\0",
        record(
            "bbb",
            "",
            "HEAD -> main, tag: v1,beta, tag: v2, origin/main",
            "aaa"
        ),
        record("aaa", "Body\nlines", "", "")
    );

    let commits = parse_log(&output);

    assert_eq!(commits.len(), 2);
    assert_eq!(commits[0].sha, "bbb");
    assert_eq!(commits[0].short_sha, "abcdef");
    assert_eq!(commits[0].body, "");
    assert_eq!(commits[0].tags, vec!["v1,beta", "v2"]);
    assert_eq!(commits[0].parent_shas, vec!["aaa"]);
    assert_eq!(commits[0].source, "refs/heads/main");
    assert_eq!(commits[0].author.name, "Ada");
    assert_eq!(commits[0].committer.timezone_offset_minutes, -120);
    assert!(!commits[0].authored_by_committer());
    assert_eq!(
        commits[0].trailers,
        vec![Trailer {
            token: "Signed-off-by".into(),
            value: "Ada <ada@x>".into()
        }]
    );
    assert_eq!(commits[1].body, "Body\nlines");
    assert!(commits[1].is_root());
    assert!(commits[1].tags.is_empty());
}

#[test]
fn parses_an_empty_log() {
    assert!(parse_log("").is_empty());
}

#[test]
fn reads_the_log_of_a_repository() {
    let repo = TestRepo::empty();
    repo.write("a.txt", "one");
    let first_sha = repo.commit_all_at("First", "1700000000 +0100");
    repo.write("a.txt", "two");
    let second_sha = repo.commit_all_at("Second\n\nThe body\n\nFixes: #3", "1700000100 +0100");
    repo.run(&["tag", "v1"]);

    let commits = log(&repo.git(), None, Some(10), None, &[]).unwrap();

    assert_eq!(commits.len(), 2);
    let second = &commits[0];
    assert_eq!(second.sha, second_sha);
    assert_eq!(second.summary, "Second");
    assert_eq!(second.body.trim(), "The body\n\nFixes: #3");
    assert_eq!(second.parent_shas, vec![first_sha.clone()]);
    assert_eq!(second.branches, "HEAD -> main, tag: v1");
    assert_eq!(second.tags, vec!["v1"]);
    assert_eq!(second.author.to_string(), "Solaire <solaire@astora>");
    assert_eq!(second.author.date_seconds, 1700000100);
    assert_eq!(second.author.timezone_offset_minutes, 60);
    assert_eq!(second.trailers[0].token, "Fixes");
    assert_eq!(commits[1].sha, first_sha);

    let skipped = log(&repo.git(), None, Some(10), Some(1), &[]).unwrap();
    assert_eq!(skipped.len(), 1);
    assert_eq!(skipped[0].sha, first_sha);
}

#[test]
fn reads_the_stash_list() {
    let repo = TestRepo::empty();
    repo.write("a.txt", "one");
    repo.commit_all_at("First", "1700000000 +0000");
    repo.write("a.txt", "changed");
    repo.run(&["stash", "push", "-q", "-m", "wip"]);

    let stashes = read_commits(&repo.git(), &["stash", "list"]).unwrap();

    assert_eq!(stashes.len(), 1);
    assert!(stashes[0].summary.ends_with("wip"));
    assert_eq!(stashes[0].parent_shas.len(), 2);
}

fn commit_at(repo: &TestRepo, message: &str, committer_date_seconds: i64) -> String {
    let date = format!("@{committer_date_seconds} +0000");
    let output = crate::test_repo::try_git_in(
        repo.git().cwd(),
        &["commit", "-q", "--allow-empty", "-m", message],
        &[("GIT_COMMITTER_DATE", &date)],
    );
    assert!(output.status.success());
    repo.head()
}

#[test]
fn grep_commits_finds_the_message_or_author_ignoring_case_newest_first() {
    let repo = TestRepo::empty();
    let fix = commit_at(&repo, "Fix the graph", 1_700_000_100);
    commit_at(&repo, "Add search", 1_700_000_200);
    let lanes = commit_at(&repo, "Graph lanes", 1_700_000_300);

    let found = grep_commits(&repo.git(), "GRAPH", &["--branches"], 10).unwrap();
    let shas: Vec<&str> = found.iter().map(|commit| commit.sha.as_str()).collect();
    assert_eq!(shas, [lanes.as_str(), fix.as_str()]);
    assert_eq!(found[0].committer_date_seconds, 1_700_000_300);

    let by_author = grep_commits(&repo.git(), "solaire", &["--branches"], 2).unwrap();
    assert_eq!(by_author.len(), 2);
    assert!(
        grep_commits(&repo.git(), "g.aph", &[], 10)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn counts_the_commits_since_a_committer_date() {
    let repo = TestRepo::empty();
    commit_at(&repo, "one", 1_700_000_100);
    commit_at(&repo, "two", 1_700_000_200);
    commit_at(&repo, "three", 1_700_000_300);
    assert_eq!(
        count_commits_since(&repo.git(), &["--branches"], 1_700_000_200).unwrap(),
        2
    );
    assert_eq!(
        count_commits_since(&repo.git(), &[], 1_700_000_301).unwrap(),
        0
    );
}
