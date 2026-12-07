use super::*;
use crate::status::test_repo::{TestRepo, configure, git_in, try_git_in};

// Runs the plans against a real repository: what matters is where git ends up, not the commands picked.
struct Fixture {
    repo: TestRepo,
}

impl Fixture {
    fn new() -> Self {
        Self {
            repo: TestRepo::new(),
        }
    }

    fn git(&self, args: &[&str]) -> String {
        self.repo.run(args)
    }

    fn fails(&self, args: &[&str]) -> bool {
        !try_git_in(&self.repo.path, args, &[]).status.success()
    }

    fn git_with(&self, args: &[&str], extra_env: &[(&str, &str)]) {
        let output = try_git_in(&self.repo.path, args, extra_env);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn write(&self, file: &str, content: &str) {
        self.repo.write(file, content);
    }

    fn commit(&self, file: &str) -> String {
        self.repo.commit(file, file, &format!("add {file}"))
    }

    fn commit_with(&self, file: &str, content: &str, message: &str) -> String {
        self.repo.commit(file, content, message)
    }

    fn head(&self) -> String {
        self.repo.head()
    }

    fn branch(&self) -> String {
        self.git(&["rev-parse", "--abbrev-ref", "HEAD"])
    }

    fn status(&self) -> String {
        self.git(&["status", "--porcelain"])
    }

    fn reflog(&self) -> Vec<ReflogEntry> {
        reflog(&self.repo.git()).unwrap()
    }

    /// A git command run by the user through the app.
    fn act(&self, args: &[&str]) -> Result<()> {
        let git = self.repo.git();
        run_journaled(&git, args, || {
            run_git(&git, &strings(args), None, None).map(|_| ())
        })
    }

    fn run(&self, plan: Option<UndoPlan>) -> String {
        let plan = plan.expect("Nothing to do");
        run_plan(&self.repo.git(), &plan).unwrap();
        plan.label
    }

    fn undo(&self) -> String {
        self.run(plan_undo(&self.reflog()))
    }

    fn redo(&self) -> String {
        self.run(plan_redo(&self.reflog()))
    }

    fn undo_label(&self) -> Option<String> {
        plan_undo(&self.reflog()).map(|plan| plan.label)
    }

    fn redo_label(&self) -> Option<String> {
        plan_redo(&self.reflog()).map(|plan| plan.label)
    }
}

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

fn feature_with(f: &Fixture, file: &str) -> String {
    f.git(&["checkout", "-q", "-b", "feature"]);
    let tip = f.commit(file);
    f.git(&["checkout", "-q", "main"]);
    tip
}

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

// journal

#[test]
fn journals_on_a_detached_head() {
    let f = Fixture::new();
    f.git(&["checkout", "-q", "--detach"]);
    f.act(&["branch", "feature"]).unwrap();

    assert_eq!(f.undo(), "Undo creation of branch feature");
    assert_eq!(f.git(&["branch", "--list", "feature"]), "");
}

/// A git that doesn't know `reflog write`.
#[cfg(unix)]
fn old_git(f: &Fixture) -> Git {
    use std::os::unix::fs::PermissionsExt;
    let script = f.repo.root.path().join("old-git");
    std::fs::write(
        &script,
        "#!/bin/sh\nif [ \"$1\" = reflog ]; then echo 'unknown subcommand' >&2; exit 1; fi\nexec git \"$@\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    Git {
        cwd: f.repo.path.clone(),
        bin: script.to_string_lossy().into_owned(),
    }
}

#[cfg(unix)]
#[test]
fn journals_with_a_git_too_old_for_reflog_write() {
    let f = Fixture::new();
    let old = old_git(&f);
    f.git(&["tag", "v1"]);
    run_journaled(&old, &["tag", "-d", "v1"], || old.run(&["tag", "-d", "v1"])).unwrap();

    let plan = plan_undo(&f.reflog()).unwrap();
    assert_eq!(plan.label, "Undo deletion of tag v1");
    run_plan(&old, &plan).unwrap();
    assert_eq!(f.git(&["tag"]), "v1");
    assert_eq!(f.redo_label().as_deref(), Some("Redo deletion of tag v1"));
}

#[test]
fn leaves_alone_commands_the_reflog_already_tells_about_and_read_only_ones() {
    let commands: [&[&str]; 8] = [
        &["commit", "-m", "x"],
        &["checkout", "main"],
        &["branch"],
        &["branch", "-d", "-r", "origin/x"],
        &["stash", "list"],
        &["tag", "v1"],
        &["fetch", "--prune"],
        &["push", "origin", "a:b"],
    ];
    for args in commands {
        assert!(journal_for(args).is_none(), "{}", args.join(" "));
    }
}

// reflog parsing

#[test]
fn keeps_tabs_of_the_subject() {
    assert_eq!(
        parse_reflog("abc\tcommit: a\tb\ndef\tcommit (initial): x\n"),
        vec![
            ReflogEntry {
                sha: "abc".into(),
                subject: "commit: a\tb".into()
            },
            ReflogEntry {
                sha: "def".into(),
                subject: "commit (initial): x".into()
            },
        ]
    );
}

#[test]
fn reads_back_the_action_behind_our_own_entries() {
    let entry = |sha: &str, subject: &str| ReflogEntry {
        sha: sha.into(),
        subject: subject.into(),
    };
    let actions = to_actions(&[
        entry("b", "gitgud redo: checkout: moving from main to feature"),
        entry("a", "gitgud undo: checkout: moving from main to feature"),
        entry("b", "gitgud redo: commit: tidy: updating HEAD"),
        entry("a", "gitgud undo: commit: tidy: moving to a"),
        entry("b", "commit: tidy"),
        entry("a", "commit (initial): start"),
    ]);
    let summary: Vec<_> = actions
        .iter()
        .map(|action| {
            (
                action.kind,
                action.marker,
                action.subject.as_str(),
                action.previous_sha.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            (
                UndoKind::Checkout,
                Some(Marker::Redo),
                "checkout: moving from main to feature",
                Some("a")
            ),
            (
                UndoKind::Checkout,
                Some(Marker::Undo),
                "checkout: moving from main to feature",
                Some("b")
            ),
            (
                UndoKind::Commit,
                Some(Marker::Redo),
                "commit: tidy",
                Some("a")
            ),
            (
                UndoKind::Commit,
                Some(Marker::Undo),
                "commit: tidy",
                Some("b")
            ),
            (UndoKind::Commit, None, "commit: tidy", Some("a")),
            (UndoKind::Commit, None, "commit (initial): start", None),
        ]
    );
}

#[test]
fn journal_subjects_keep_the_2x_json() {
    let payload = JournalPayload::RemoteDelete {
        remote: "origin".into(),
        refname: "refs/tags/v1".into(),
        sha: "abc".into(),
    };
    assert_eq!(
        journal_subject(&payload, Some(Marker::Undo)),
        r#"gitgud undo: did: {"t":"remote-delete","remote":"origin","ref":"refs/tags/v1","sha":"abc"}"#
    );
    assert_eq!(
        parse_journal(r#"did: {"t":"stash","sha":"abc","msg":"WIP on main"}"#),
        Some(JournalPayload::Stash {
            sha: "abc".into(),
            message: "WIP on main".into()
        })
    );
}
