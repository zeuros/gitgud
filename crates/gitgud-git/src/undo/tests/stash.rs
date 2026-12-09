//! Undo / redo of stashes.

use super::*;

// stash

const DIRTY: &str = " M a\nA  staged\n?? untracked";

fn stashes(f: &Fixture) -> String {
    f.git(&["stash", "list", "--format=%H %gs"])
}

/// A modified file, a staged new one and an untracked one.
fn dirty(f: &Fixture) {
    f.write("a", "edited");
    f.write("staged", "staged");
    f.git(&["add", "staged"]);
    f.write("untracked", "untracked");
}

#[test]
fn undo_of_a_stash_gives_the_changes_back_as_they_were_redo_stashes_them_again() {
    let f = Fixture::new();
    dirty(&f);
    f.act(&["stash", "-u"]).unwrap();
    let stashed = stashes(&f);
    assert_eq!(f.status(), "");

    assert_eq!(f.undo(), "Undo stash");
    assert_eq!(f.status(), DIRTY);
    assert_eq!(stashes(&f), "");

    assert_eq!(f.redo(), "Redo stash");
    assert_eq!(f.status(), "");
    // The very same stash: the actions to redo next may refer to it.
    assert_eq!(stashes(&f), stashed);

    f.undo();
    assert_eq!(f.status(), DIRTY);
    assert_eq!(stashes(&f), "");
}

#[test]
fn a_stash_with_nothing_to_stash_is_not_an_action() {
    let f = Fixture::new();
    f.commit("b");
    f.act(&["stash", "-u"]).unwrap();
    assert_eq!(f.undo_label().as_deref(), Some("Undo commit: add b"));
}

#[test]
fn undoes_stashes_one_after_the_other() {
    let f = Fixture::new();
    f.commit("b");
    f.write("a", "edited");
    f.act(&["stash"]).unwrap();
    f.write("b", "edited");
    f.act(&["stash"]).unwrap();

    f.undo();
    assert_eq!(f.status(), " M b");
    f.undo();
    assert_eq!(f.status(), " M a\n M b");
    assert_eq!(stashes(&f), "");
}

#[test]
fn undo_of_a_pop_puts_the_stash_back_and_cleans_the_working_tree() {
    let f = Fixture::new();
    dirty(&f);
    f.act(&["stash", "-u"]).unwrap();
    let stashed = stashes(&f);
    f.act(&["stash", "pop"]).unwrap();
    assert_eq!(stashes(&f), "");

    assert!(f.undo().starts_with("Undo pop of stash \"WIP on main: "));
    assert_eq!(f.status(), "");
    assert_eq!(stashes(&f), stashed);

    f.redo();
    assert_eq!(stashes(&f), "");
    assert_eq!(f.status(), DIRTY);
}

#[test]
fn undo_of_a_pop_leaves_alone_the_changes_made_elsewhere_since() {
    let f = Fixture::new();
    f.commit("other");
    f.write("a", "edited");
    f.act(&["stash"]).unwrap();
    f.act(&["stash", "pop"]).unwrap();
    f.write("other", "work in progress");

    f.undo();
    assert_eq!(f.status(), " M other");
}

#[test]
fn undo_of_a_pop_keeps_what_was_staged_elsewhere() {
    let f = Fixture::new();
    f.commit("other");
    f.write("untracked", "untracked");
    f.act(&["stash", "-u"]).unwrap(); // a stash of untracked files only
    f.write("other", "staged");
    f.git(&["add", "other"]);
    f.act(&["stash", "pop"]).unwrap();

    f.undo();
    assert_eq!(f.status(), "M  other");
}

#[test]
fn undo_of_an_apply_cleans_the_working_tree_and_keeps_the_stash() {
    let f = Fixture::new();
    f.write("a", "edited");
    f.write("untracked", "untracked");
    f.act(&["stash", "-u"]).unwrap();
    let stashed = stashes(&f);
    f.act(&["stash", "apply", "stash@{0}"]).unwrap();

    assert_eq!(f.undo(), "Undo stash apply");
    assert_eq!(f.status(), "");
    assert_eq!(stashes(&f), stashed);

    f.redo();
    assert_eq!(f.status(), " M a\n?? untracked");
    assert_eq!(stashes(&f), stashed);
}

#[test]
fn undo_of_a_drop_brings_the_stash_back_even_from_the_middle_of_the_list() {
    let f = Fixture::new();
    f.write("a", "first");
    f.act(&["stash"]).unwrap();
    let first = f.git(&["rev-parse", "stash@{0}"]);
    f.write("a", "second");
    f.act(&["stash"]).unwrap();
    f.act(&["stash", "drop", "stash@{1}"]).unwrap();
    assert!(!stashes(&f).contains(&first));

    assert!(f.undo().starts_with("Undo drop of stash \"WIP on main: "));
    assert!(stashes(&f).contains(&format!("{first} WIP on main")));
    assert_eq!(stashes(&f).lines().count(), 2);

    f.redo();
    assert!(!stashes(&f).contains(&first));
    assert_eq!(stashes(&f).lines().count(), 1);
}

#[test]
fn stashes_interleave_with_commits_in_the_order_things_happened() {
    let f = Fixture::new();
    let a = f.head();
    f.write("a", "edited");
    f.act(&["stash"]).unwrap();
    let b = f.commit("b");
    f.act(&["stash", "pop"]).unwrap();

    assert!(f.undo().starts_with("Undo pop"));
    assert_eq!(f.undo(), "Undo commit: add b");
    f.git(&["reset", "-q", "--hard"]);
    assert_eq!(f.head(), a);
    assert_eq!(f.undo(), "Undo stash");
    assert_eq!(f.status(), " M a");

    f.redo();
    f.redo();
    assert_eq!(f.head(), b);
    f.redo();
    assert_eq!(f.status(), " M a");
    assert_eq!(f.redo_label(), None);
}
