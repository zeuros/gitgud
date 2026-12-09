//! Undo / redo of branch, tag and remote ref changes.

use super::*;

// branches

fn branches(f: &Fixture) -> String {
    f.git(&[
        "for-each-ref",
        "--format=%(refname:short) %(objectname)",
        "refs/heads",
    ])
}

#[test]
fn undo_of_a_branch_creation() {
    let f = Fixture::new();
    let before = branches(&f);
    f.act(&["branch", "feature", &f.head()]).unwrap();
    let after = branches(&f);

    assert_eq!(f.undo(), "Undo creation of branch feature");
    assert_eq!(branches(&f), before);
    f.redo();
    assert_eq!(branches(&f), after);
}

#[test]
fn undo_of_a_branch_deletion_restores_it_where_it_was_upstream_included() {
    let f = Fixture::new();
    let a = f.head();
    f.commit("b");
    f.git(&["branch", "feature", &a]);
    f.git(&["branch", "--set-upstream-to=main", "feature"]);
    let before = branches(&f);
    f.act(&["branch", "-D", "feature"]).unwrap();
    assert!(!branches(&f).contains("feature"));

    assert_eq!(f.undo(), "Undo deletion of branch feature");
    assert_eq!(branches(&f), before);
    assert_eq!(
        f.git(&["rev-parse", "--abbrev-ref", "feature@{upstream}"]),
        "main"
    );

    f.redo();
    assert!(!branches(&f).contains("feature"));
}

#[test]
fn undo_of_a_branch_rename_of_the_current_branch_too() {
    let f = Fixture::new();
    f.git(&["branch", "feature"]);
    f.act(&["branch", "-m", "feature", "feat/renamed"]).unwrap();
    f.act(&["branch", "-m", "main", "trunk"]).unwrap();
    assert_eq!(f.branch(), "trunk");

    assert_eq!(f.undo(), "Undo rename of main to trunk");
    assert_eq!(f.branch(), "main");
    assert_eq!(f.undo(), "Undo rename of feature to feat/renamed");
    assert!(branches(&f).contains("feature "));

    f.redo();
    f.redo();
    assert_eq!(f.branch(), "trunk");
    assert!(branches(&f).contains("feat/renamed "));
}

#[test]
fn undo_of_a_branch_moved_without_being_checked_out() {
    let f = Fixture::new();
    let a = f.head();
    f.git(&["branch", "feature"]);
    let b = f.commit("b");
    f.act(&["update-ref", "refs/heads/feature", &b]).unwrap();

    assert_eq!(f.undo(), "Undo move of branch feature");
    assert_eq!(f.git(&["rev-parse", "feature"]), a);
    assert_eq!(f.head(), b);
    f.redo();
    assert_eq!(f.git(&["rev-parse", "feature"]), b);
}

#[test]
fn undo_of_a_fast_forward_of_a_branch_that_is_not_checked_out() {
    let f = Fixture::new();
    let a = f.head();
    f.git(&["branch", "feature"]);
    let b = f.commit("b");
    f.act(&["fetch", ".", "main:feature"]).unwrap();
    assert_eq!(f.git(&["rev-parse", "feature"]), b);

    assert_eq!(f.undo(), "Undo move of branch feature");
    assert_eq!(f.git(&["rev-parse", "feature"]), a);
    f.redo();
    assert_eq!(f.git(&["rev-parse", "feature"]), b);
}

// tags

#[test]
fn undo_of_a_tag_deletion() {
    let f = Fixture::new();
    f.git(&["tag", "v1"]);
    f.act(&["tag", "-d", "v1"]).unwrap();
    assert_eq!(f.git(&["tag"]), "");

    assert_eq!(f.undo(), "Undo deletion of tag v1");
    assert_eq!(f.git(&["rev-parse", "v1"]), f.head());
    f.redo();
    assert_eq!(f.git(&["tag"]), "");
}

#[test]
fn undo_of_an_annotated_tag_deletion_keeps_its_message() {
    let f = Fixture::new();
    f.git(&["tag", "-a", "v1", "-m", "first release"]);
    let tag_object = f.git(&["rev-parse", "v1"]);
    f.act(&["tag", "-d", "v1"]).unwrap();

    f.undo();
    assert_eq!(f.git(&["rev-parse", "v1"]), tag_object);
    assert_eq!(
        f.git(&["tag", "-l", "--format=%(contents:subject)", "v1"]),
        "first release"
    );
}

// remote

fn with_origin() -> Fixture {
    let f = Fixture::new();
    let root = f.repo.root.path();
    git_in(root, &["init", "-q", "--bare", "origin.git"]);
    let origin_path = root.join("origin.git");
    f.git(&["remote", "add", "origin", origin_path.to_str().unwrap()]);
    f.git(&["push", "-q", "origin", "main"]);
    f
}

fn remote_refs(f: &Fixture) -> String {
    f.git(&["ls-remote", "origin"])
}

#[test]
fn undo_of_a_remote_branch_deletion_pushes_it_back_where_it_was() {
    let f = with_origin();
    let tip = feature_with(&f, "f");
    f.git(&["push", "-q", "origin", "feature"]);
    let before = remote_refs(&f);
    f.act(&["push", "origin", "--delete", "feature"]).unwrap();
    assert!(!remote_refs(&f).contains("feature"));

    assert_eq!(f.undo(), "Undo deletion of origin/feature");
    assert_eq!(remote_refs(&f), before);
    assert_eq!(f.git(&["rev-parse", "origin/feature"]), tip);

    assert_eq!(f.redo(), "Redo deletion of origin/feature");
    assert!(!remote_refs(&f).contains("feature"));
}

#[test]
fn undo_of_a_remote_branch_deletion_works_once_the_local_branch_is_gone_too() {
    let f = with_origin();
    feature_with(&f, "f");
    f.git(&["push", "-q", "origin", "feature"]);
    let before = remote_refs(&f);
    f.act(&["push", "origin", "--delete", "feature"]).unwrap();
    f.act(&["branch", "-D", "feature"]).unwrap();

    f.undo();
    f.undo();
    assert_eq!(remote_refs(&f), before);
}

#[test]
fn undo_of_the_deletion_of_a_remote_tag() {
    let tags: [&[&str]; 2] = [&["tag", "v1"], &["tag", "-a", "v1", "-m", "first release"]];
    for tag in tags {
        let f = with_origin();
        f.git(tag);
        f.git(&["push", "-q", "origin", "v1"]);
        let before = remote_refs(&f);
        f.act(&["push", "origin", "--delete", "v1"]).unwrap();
        assert!(!remote_refs(&f).contains("v1"));

        assert_eq!(f.undo(), "Undo deletion of tag v1 on origin");
        assert_eq!(remote_refs(&f), before);

        f.redo();
        assert!(!remote_refs(&f).contains("v1"));
    }
}

#[test]
fn does_not_journal_a_deletion_the_remote_refused() {
    let f = with_origin();
    assert!(f.act(&["push", "origin", "--delete", "nope"]).is_err());
    assert_eq!(f.undo_label(), None);
}
