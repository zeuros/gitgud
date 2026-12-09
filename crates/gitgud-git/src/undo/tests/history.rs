//! Undo / redo of the actions that move HEAD: commit, checkout, merge, reset, rebase, pull.

use super::*;

// commit

#[test]
fn undo_of_a_commit_hands_the_changes_back_staged_redo_restores_the_very_same_commit() {
    let f = Fixture::new();
    let a = f.head();
    let b = f.commit("b");

    assert_eq!(f.undo(), "Undo commit: add b");
    assert_eq!(f.head(), a);
    assert_eq!(f.status(), "A  b");

    assert_eq!(f.redo(), "Redo commit: add b");
    assert_eq!(f.head(), b);
    assert_eq!(f.status(), "");
}

#[test]
fn redo_restores_the_commit_even_when_its_changes_were_discarded_meanwhile() {
    let f = Fixture::new();
    let b = f.commit("b");
    f.undo();
    f.git(&["reset", "-q", "--hard"]);

    f.redo();
    assert_eq!(f.head(), b);
    assert_eq!(f.status(), "");
}

#[test]
fn redo_restores_the_commit_even_when_its_changes_were_unstaged_meanwhile() {
    let f = Fixture::new();
    let b = f.commit("b");
    f.undo();
    f.git(&["restore", "--staged", "b"]);

    f.redo();
    assert_eq!(f.head(), b);
    assert_eq!(f.status(), "");
}

#[test]
fn undo_of_an_amend_goes_back_to_the_commit_as_it_was() {
    let f = Fixture::new();
    let b = f.commit("b");
    f.write("b", "amended");
    f.git(&["commit", "-q", "-a", "--amend", "-m", "add b, better"]);
    let amended = f.head();

    assert_eq!(f.undo(), "Undo amend: add b, better");
    assert_eq!(f.head(), b);
    assert_eq!(f.status(), "M  b");

    f.redo();
    assert_eq!(f.head(), amended);
    assert_eq!(f.status(), "");
}

#[test]
fn cannot_undo_the_first_commit_of_a_repository() {
    let f = Fixture::new();
    assert_eq!(plan_undo(&f.reflog()), None);
}

// history walking

#[test]
fn successive_undos_walk_back_in_history_instead_of_toggling_the_last_one() {
    let f = Fixture::new();
    let a = f.head();
    let b = f.commit("b");
    let c = f.commit("c");
    let d = f.commit("d");

    f.undo();
    assert_eq!(f.head(), c);
    assert_eq!(f.undo_label().as_deref(), Some("Undo commit: add c"));
    f.git(&["reset", "-q", "--hard"]); // drops the changes handed back, so they don't pile up
    f.undo();
    assert_eq!(f.head(), b);
    f.git(&["reset", "-q", "--hard"]);
    f.undo();
    assert_eq!(f.head(), a);
    assert_eq!(f.undo_label(), None);

    assert_eq!(f.redo_label().as_deref(), Some("Redo commit: add b"));
    f.redo();
    assert_eq!(f.head(), b);
    f.redo();
    assert_eq!(f.head(), c);
    f.redo();
    assert_eq!(f.head(), d);
    assert_eq!(f.redo_label(), None);
    assert_eq!(f.undo_label().as_deref(), Some("Undo commit: add d"));
}

#[test]
fn a_redo_can_be_undone_and_that_undo_redone() {
    let f = Fixture::new();
    let a = f.head();
    let b = f.commit("b");

    f.undo();
    f.redo();
    assert_eq!(f.undo(), "Undo commit: add b");
    assert_eq!(f.head(), a);
    assert_eq!(f.redo(), "Redo commit: add b");
    assert_eq!(f.head(), b);
    assert_eq!(f.redo_label(), None);
}

#[test]
fn undo_after_undo_and_redo_still_reaches_older_actions() {
    let f = Fixture::new();
    let a = f.head();
    f.commit("b");
    f.commit("c");

    f.undo();
    f.redo();
    f.undo();
    f.git(&["reset", "-q", "--hard"]);
    assert_eq!(f.undo(), "Undo commit: add b");
    assert_eq!(f.head(), a);
}

#[test]
fn a_new_action_after_an_undo_drops_the_redo_and_becomes_the_next_thing_to_undo() {
    let f = Fixture::new();
    let a = f.head();
    f.commit("b");
    f.undo();
    f.git(&["reset", "-q", "--hard"]);
    let c = f.commit("c");

    assert_eq!(f.redo_label(), None);
    assert_eq!(f.undo_label().as_deref(), Some("Undo commit: add c"));
    f.undo();
    assert_eq!(f.head(), a);
    // The undone commit b is not offered again.
    assert_eq!(f.undo_label(), None);
    f.redo();
    assert_eq!(f.head(), c);
}

#[test]
fn ignores_actions_that_leave_head_in_place() {
    let f = Fixture::new();
    let a = f.head();
    f.commit("b");
    f.write("b", "wip");
    f.git(&["stash", "-q"]);
    f.write("c", "c");
    f.git(&["add", "c"]);
    f.git(&["reset", "-q"]);

    assert_eq!(f.undo(), "Undo commit: add b");
    assert_eq!(f.head(), a);
}

// checkout

#[test]
fn undo_of_a_checkout_goes_back_to_the_previous_branch_redo_returns() {
    let f = Fixture::new();
    f.git(&["branch", "feature"]);
    f.git(&["checkout", "-q", "feature"]);

    assert_eq!(f.undo(), "Undo checkout of feature");
    assert_eq!(f.branch(), "main");
    assert_eq!(f.redo(), "Redo checkout of feature");
    assert_eq!(f.branch(), "feature");
    assert_eq!(f.undo(), "Undo checkout of feature");
    assert_eq!(f.branch(), "main");
}

#[test]
fn handles_branches_created_on_checkout_and_names_with_slashes() {
    let f = Fixture::new();
    f.git(&["checkout", "-q", "-b", "feat/bonfire"]);
    f.undo();
    assert_eq!(f.branch(), "main");
    f.redo();
    assert_eq!(f.branch(), "feat/bonfire");
}

#[test]
fn undo_of_a_detached_checkout_returns_to_the_branch_redo_detaches_again() {
    let f = Fixture::new();
    let a = f.head();
    f.commit("b");
    f.git(&["checkout", "-q", &a]);

    f.undo();
    assert_eq!(f.branch(), "main");
    f.redo();
    assert_eq!(f.branch(), "HEAD");
    assert_eq!(f.head(), a);
}

#[test]
fn undo_from_a_branch_back_to_a_detached_head() {
    let f = Fixture::new();
    let a = f.head();
    f.commit("b");
    f.git(&["checkout", "-q", "--detach", &a]);
    f.git(&["checkout", "-q", "main"]);

    f.undo();
    assert_eq!(f.branch(), "HEAD");
    assert_eq!(f.head(), a);
}

#[test]
fn checkouts_mix_with_commits() {
    let f = Fixture::new();
    f.git(&["checkout", "-q", "-b", "feature"]);
    let b = f.commit("b");

    f.undo();
    f.git(&["reset", "-q", "--hard"]);
    f.undo();
    assert_eq!(f.branch(), "main");
    f.redo();
    assert_eq!(f.branch(), "feature");
    f.redo();
    assert_eq!(f.head(), b);
}

// merge

#[test]
fn undo_of_a_fast_forward() {
    let f = Fixture::new();
    let a = f.head();
    let tip = feature_with(&f, "f");
    f.git(&["merge", "-q", "feature"]);

    assert_eq!(f.undo(), "Undo merge feature");
    assert_eq!(f.head(), a);
    assert_eq!(f.status(), "");
    assert_eq!(f.branch(), "main");
    f.redo();
    assert_eq!(f.head(), tip);
}

#[test]
fn undo_of_a_merge_commit() {
    let f = Fixture::new();
    feature_with(&f, "f");
    let b = f.commit("b");
    f.git(&["merge", "-q", "--no-edit", "feature"]);
    let merged = f.head();

    f.undo();
    assert_eq!(f.head(), b);
    assert_eq!(f.status(), "");
    f.redo();
    assert_eq!(f.head(), merged);
    assert_eq!(f.status(), "");
}

#[test]
fn undo_of_a_merge_concluded_after_conflicts() {
    let f = Fixture::new();
    f.git(&["checkout", "-q", "-b", "feature"]);
    f.commit_with("a", "theirs", "theirs");
    f.git(&["checkout", "-q", "main"]);
    let ours = f.commit_with("a", "ours", "ours");
    assert!(f.fails(&["merge", "feature"]));
    f.write("a", "resolved");
    f.git(&["add", "a"]);
    f.git(&["commit", "-q", "--no-edit"]);

    assert!(f.undo().starts_with("Undo merge: "));
    assert_eq!(f.head(), ours);
    assert_eq!(f.status(), "");
}

#[test]
fn undo_of_a_merge_keeps_unrelated_local_changes() {
    let f = Fixture::new();
    let a = f.head();
    feature_with(&f, "f");
    f.git(&["merge", "-q", "feature"]);
    f.write("a", "work in progress");

    f.undo();
    assert_eq!(f.head(), a);
    assert_eq!(f.status(), " M a");
}

// cherry-pick and revert

#[test]
fn undo_of_a_cherry_pick_removes_the_commit() {
    let f = Fixture::new();
    let a = f.head();
    let picked_sha = feature_with(&f, "f");
    f.git(&["cherry-pick", &picked_sha]);
    let picked = f.head();

    assert_eq!(f.undo(), "Undo cherry-pick: add f");
    assert_eq!(f.head(), a);
    assert_eq!(f.status(), "");
    f.redo();
    assert_eq!(f.head(), picked);
}

#[test]
fn undo_of_a_revert() {
    let f = Fixture::new();
    let b = f.commit("b");
    f.git(&["revert", "--no-edit", &b]);
    let reverted = f.head();

    assert_eq!(f.undo(), "Undo revert: \"add b\"");
    assert_eq!(f.head(), b);
    assert_eq!(f.status(), "");
    f.redo();
    assert_eq!(f.head(), reverted);
}

// reset

#[test]
fn undo_of_a_hard_reset_brings_the_commits_back() {
    let f = Fixture::new();
    let a = f.head();
    f.commit("b");
    let c = f.commit("c");
    f.git(&["reset", "-q", "--hard", &a]);

    assert_eq!(f.undo(), format!("Undo reset to {a}"));
    assert_eq!(f.head(), c);
    assert_eq!(f.status(), "");
    f.redo();
    assert_eq!(f.head(), a);
    assert_eq!(f.status(), "");
}

#[test]
fn undo_of_a_soft_or_mixed_reset_leaves_a_clean_working_tree() {
    for mode in ["--soft", "--mixed"] {
        let f = Fixture::new();
        f.commit("b");
        f.write("a", "edited");
        f.git(&["add", "a"]);
        let c = f.commit("c"); // edits a file and adds one, both left behind by the reset
        f.git(&["reset", "-q", mode, "HEAD~1"]);

        f.undo();
        assert_eq!(f.head(), c, "{mode}");
        assert_eq!(f.status(), "", "{mode}");
    }
}

#[test]
fn undo_of_a_reset_keeps_unrelated_local_changes() {
    let f = Fixture::new();
    let b = f.commit("b");
    f.commit("c");
    f.write("a", "work in progress");
    f.git(&["reset", "-q", "--keep", &b]);

    f.undo();
    assert_eq!(f.status(), " M a");
}

// rebase

fn diverge(f: &Fixture) -> String {
    f.git(&["checkout", "-q", "-b", "feature"]);
    f.commit("f1");
    let tip = f.commit("f2");
    f.git(&["checkout", "-q", "main"]);
    f.commit("m");
    f.git(&["checkout", "-q", "feature"]);
    tip
}

#[test]
fn undo_of_a_rebase_puts_the_branch_back_as_a_whole() {
    let f = Fixture::new();
    let tip = diverge(&f);
    f.git(&["rebase", "-q", "main"]);
    let rebased = f.head();

    assert_eq!(f.undo(), "Undo rebase");
    assert_eq!(f.head(), tip);
    assert_eq!(f.branch(), "feature");
    assert_eq!(f.status(), "");

    assert_eq!(f.redo(), "Redo rebase");
    assert_eq!(f.head(), rebased);
    assert_eq!(f.branch(), "feature");
}

#[test]
fn undo_steps_over_a_rebase_to_reach_the_action_before_it() {
    let f = Fixture::new();
    diverge(&f);
    f.git(&["rebase", "-q", "main"]);
    f.undo();
    // Next in line is the checkout of feature that preceded the rebase.
    assert_eq!(f.undo(), "Undo checkout of feature");
    assert_eq!(f.branch(), "main");
}

#[cfg(unix)]
#[test]
fn undo_of_an_interactive_rebase_squash() {
    let f = Fixture::new();
    let b = f.commit("b");
    f.commit("c");
    let d = f.commit("d");
    f.git_with(
        &["rebase", "-q", "-i", &b],
        &[(
            "GIT_SEQUENCE_EDITOR",
            "perl -i -pe 's/^pick/fixup/ if $. == 2'",
        )],
    );
    assert_eq!(f.git(&["rev-list", "--count", &format!("{b}..HEAD")]), "1");

    f.undo();
    assert_eq!(f.head(), d);
    assert_eq!(f.status(), "");
}

fn conflicting_rebase(f: &Fixture) {
    f.git(&["checkout", "-q", "-b", "feature"]);
    f.commit_with("a", "theirs", "theirs");
    f.git(&["checkout", "-q", "main"]);
    f.commit_with("a", "ours", "ours");
    assert!(f.fails(&["rebase", "feature"]));
}

#[test]
fn skips_an_aborted_rebase() {
    let f = Fixture::new();
    conflicting_rebase(&f);
    f.git(&["rebase", "--abort"]);

    assert_eq!(f.undo_label().as_deref(), Some("Undo commit: ours"));
}

#[test]
fn offers_nothing_while_a_rebase_is_in_progress() {
    let f = Fixture::new();
    conflicting_rebase(&f);

    assert_eq!(plan_undo(&f.reflog()), None);
    assert_eq!(plan_redo(&f.reflog()), None);
    f.git(&["rebase", "--abort"]);
}

// pull

/// Makes the repo a clone of an upstream that then gets one more commit; returns that commit.
fn clone_with_upstream_ahead(f: &Fixture) -> String {
    let root = f.repo.root.path();
    let upstream = root.join("upstream");
    git_in(root, &["clone", "-q", "repo", "upstream"]);
    std::fs::remove_dir_all(&f.repo.path).unwrap();
    git_in(root, &["clone", "-q", "upstream", "repo"]);
    configure(&f.repo.path);
    configure(&upstream);
    std::fs::write(upstream.join("u"), "u").unwrap();
    git_in(&upstream, &["add", "u"]);
    git_in(&upstream, &["commit", "-q", "-m", "add u"]);
    git_in(&upstream, &["rev-parse", "HEAD"])
}

#[test]
fn undo_of_a_fast_forward_pull() {
    let f = Fixture::new();
    let upstream_tip = clone_with_upstream_ahead(&f);
    let before = f.head();
    f.git(&["pull", "-q", "--ff-only"]);

    assert_eq!(f.undo(), "Undo pull");
    assert_eq!(f.head(), before);
    assert_eq!(f.status(), "");
    f.redo();
    assert_eq!(f.head(), upstream_tip);
}

#[test]
fn undo_of_a_pull_rebase() {
    let f = Fixture::new();
    clone_with_upstream_ahead(&f);
    let local = f.commit("l");
    f.git(&["pull", "-q", "--rebase"]);
    assert_ne!(f.head(), local);

    f.undo();
    assert_eq!(f.head(), local);
    assert_eq!(f.branch(), "main");
    assert_eq!(f.status(), "");
}

#[test]
fn cannot_undo_the_clone_itself() {
    let f = Fixture::new();
    clone_with_upstream_ahead(&f);
    assert_eq!(plan_undo(&f.reflog()), None);
}

// commit drop

#[cfg(unix)]
#[test]
fn undo_of_a_commit_dropped_through_an_interactive_rebase() {
    let f = Fixture::new();
    let a = f.head();
    f.commit("b");
    let c = f.commit("c");
    f.git_with(
        &["rebase", "-q", "-i", "--empty=drop", &a],
        &[("GIT_SEQUENCE_EDITOR", "perl -i -ne 'print if $. != 1'")],
    );
    assert_eq!(f.git(&["log", "--format=%s"]), "add c\nadd a");

    assert_eq!(f.undo(), "Undo rebase");
    assert_eq!(f.head(), c);
    f.redo();
    assert_eq!(f.git(&["log", "--format=%s"]), "add c\nadd a");
}

#[test]
fn undo_of_the_tip_commit_dropped_through_a_hard_reset() {
    let f = Fixture::new();
    let b = f.commit("b");
    f.git(&["reset", "-q", "--hard", "HEAD~1"]);

    f.undo();
    assert_eq!(f.head(), b);
    assert_eq!(f.status(), "");
}
