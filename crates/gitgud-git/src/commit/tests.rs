use super::*;

fn commit(sha: &str, branches: &str, parent_shas: &[&str]) -> Commit {
    Commit {
        sha: sha.into(),
        branches: branches.into(),
        parent_shas: parent_shas.iter().map(|sha| sha.to_string()).collect(),
        ..Commit::default()
    }
}

#[test]
fn parses_an_identity() {
    let identity =
        CommitIdentity::parse("Markus Olsson <j.markus.olsson@gmail.com> 1475670580 +0200")
            .unwrap();
    assert_eq!(identity.name, "Markus Olsson");
    assert_eq!(identity.email, "j.markus.olsson@gmail.com");
    assert_eq!(identity.date_seconds, 1475670580);
    assert_eq!(identity.timezone_offset_minutes, 120);
    assert_eq!(
        identity.to_string(),
        "Markus Olsson <j.markus.olsson@gmail.com>"
    );
}

#[test]
fn parses_negative_offsets_and_empty_names() {
    let identity = CommitIdentity::parse(" <> 0 -0130").unwrap();
    assert_eq!(identity.name, "");
    assert_eq!(identity.email, "");
    assert_eq!(identity.timezone_offset_minutes, -90);
    assert!(!identity.has_name());
}

#[test]
fn rejects_an_invalid_identity() {
    assert_eq!(CommitIdentity::parse("Ada ada@x 12 +0000"), None);
    assert_eq!(CommitIdentity::parse("Ada <ada@x> yesterday +0000"), None);
    assert_eq!(CommitIdentity::parse("Ada <ada@x> 12 UTC"), None);
}

#[test]
fn makes_initials() {
    let identity = |name: &str| CommitIdentity {
        name: name.into(),
        ..CommitIdentity::default()
    };
    assert_eq!(identity("ada byron lovelace").initials(), "AB");
    assert_eq!(identity("Zeuros").initials(), "Z");
}

#[test]
fn parses_trailers() {
    let trailers = parse_unfolded_trailers(
        "Signed-off-by: Ada <ada@x>\nno separator\n:empty token\nFixes: #12",
        ":",
    );
    assert_eq!(
        trailers,
        vec![
            Trailer {
                token: "Signed-off-by".into(),
                value: "Ada <ada@x>".into()
            },
            Trailer {
                token: "Fixes".into(),
                value: "#12".into()
            },
        ]
    );
}

#[test]
fn tells_merges_and_roots() {
    assert!(commit("m", "", &["a", "b"]).is_merge());
    assert!(commit("r", "", &[]).is_root());
    assert!(!commit("c", "", &["a"]).is_merge());
}

#[test]
fn diffs_against_the_parent_or_the_base() {
    let mut file = CommittedFileChange {
        path: "a".into(),
        status: FileStatus::Modified,
        commitish: "sha".into(),
        base_commitish: None,
    };
    assert_eq!(file.before_revision(), "sha^");
    file.base_commitish = Some("older".into());
    assert_eq!(file.before_revision(), "older");
}

#[test]
fn maps_stashes_to_their_parents() {
    let stashes = [
        commit("s1", "", &["h", "i1"]),
        commit("s2", "", &["h", "i2", "u2"]),
    ];
    let by_index_parent = stashes_by_index_parent(&stashes);
    assert_eq!(by_index_parent["i1"].sha, "s1");
    assert_eq!(by_index_parent["i2"].sha, "s2");
    assert_eq!(stash_untracked_children(&stashes), vec!["u2"]);
}

#[test]
fn walks_first_parents() {
    let log = [
        commit("c", "", &["b", "x"]),
        commit("b", "", &["a"]),
        commit("a", "", &[]),
    ];
    assert_eq!(first_parent_ancestor(&log, "c", 0).unwrap().sha, "c");
    assert_eq!(first_parent_ancestor(&log, "c", 2).unwrap().sha, "a");
    assert_eq!(first_parent_ancestor(&log, "c", 3), None);
}

#[test]
fn finds_the_head_commit_detached_first() {
    let attached = [
        commit("a", "origin/main", &[]),
        commit("b", "HEAD -> main, origin/HEAD", &[]),
    ];
    assert_eq!(find_current_head_commit(&attached).unwrap().sha, "b");

    let detached = [
        commit("a", "HEAD -> main", &[]),
        commit("b", "tag: v1, HEAD", &[]),
    ];
    assert_eq!(find_current_head_commit(&detached).unwrap().sha, "b");

    assert_eq!(find_current_head_commit(&[commit("a", "main", &[])]), None);
}

#[test]
fn shortens_shas() {
    assert_eq!(short("0123456789"), "012345");
    assert_eq!(short("abc"), "abc");
}
