use super::*;
use crate::branch::tests::test_repo;

#[test]
fn parses_records_keeping_empty_fields() {
    let output = [
        "aaa",
        "stash@{0}",
        "",
        "p1 p2 p3",
        "Me",
        "me@example.com",
        "100",
        "200",
        "bbb",
        "stash@{1}",
        "WIP on main",
        "p1 p2",
        "Me",
        "me@example.com",
        "300",
        "400",
        "",
    ]
    .join("\0");
    let stashes = parse_stashes(&output).unwrap();
    assert_eq!(stashes.len(), 2);
    assert_eq!(stashes[0].summary, "");
    assert_eq!(stashes[0].parent_shas, ["p1", "p2", "p3"]);
    assert_eq!(stashes[1].stash_ref, "stash@{1}");
    assert_eq!(stashes[1].index_sha(), Some("p2"));
    assert_eq!(stashes[1].committer_timestamp, 400);
}

#[test]
fn rejects_a_truncated_record() {
    assert!(parse_stashes("aaa\0stash@{0}\0").is_err());
    assert_eq!(parse_stashes("").unwrap(), []);
}

#[test]
fn reads_stashes_from_git() {
    let (dir, git) = test_repo();
    assert_eq!(stashes(&git).unwrap(), []);

    std::fs::write(dir.path().join("untracked.txt"), "work").unwrap();
    git.run(&[
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.com",
        "stash",
        "push",
        "-q",
        "-u",
        "-m",
        "my work",
    ])
    .unwrap();

    let stashes = stashes(&git).unwrap();
    assert_eq!(stashes.len(), 1);
    assert_eq!(stashes[0].stash_ref, "stash@{0}");
    assert_eq!(stashes[0].summary, "On main: my work");
    assert_eq!(stashes[0].parent_shas.len(), 3);
    assert_eq!(stashes[0].author_name, "Test");
}
