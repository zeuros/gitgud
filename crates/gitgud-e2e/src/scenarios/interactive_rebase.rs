//! Port of `e2e/interactive-rebase.spec.ts` and `e2e/interactive-rebase-actions.spec.ts`: rewording, dropping,
//! moving, squashing, fixups and the interactive rebase dialog, without and with a conflict.

use std::path::Path;

use gitgud_git::test_repo::TestRepo;

use super::Scenario;
use super::search_merge::search;
use crate::demo_repo::DemoRepos;
use crate::driver::{DEFAULT_WAIT, Driver};

const CONTINUE: &str = "Continue";
const ABORT: &str = "Abort";

/// Rewords two past commits in a row, the uncommitted changes kept.
pub struct Reword(DemoRepos);

impl Scenario for Reword {
    const NAME: &'static str = "reword";

    fn create() -> Self {
        Self(DemoRepos::create())
    }

    fn repo_path(&self) -> &Path {
        &self.0.base
    }

    fn run(&self, app: &mut impl Driver) {
        let repos = &self.0;
        let subjects_before = repos.git(&["log", "--format=%s"]);
        let status_before = repos.git(&["status", "--porcelain"]);
        app.wait_until_shows("✨ feat: add base styles");

        reword(app, "✨ feat: add base styles", " for every page");
        reword(app, "✨ feat: add HTML structure", " of the page");

        let subjects_after = subjects_before
            .replace(
                "✨ feat: add base styles",
                "✨ feat: add base styles for every page",
            )
            .replace(
                "✨ feat: add HTML structure",
                "✨ feat: add HTML structure of the page",
            );
        assert_eq!(repos.git(&["log", "--format=%s"]), subjects_after);
        assert!(!repos.base.join(".git/rebase-merge").exists());
        assert_eq!(repos.git(&["status", "--porcelain"]), status_before);
        assert_eq!(repos.git(&["stash", "list"]), "");
    }
}

/// Selects the commit `subject`, appends `suffix` to its summary and waits for the rewritten commit in the log.
fn reword(app: &mut impl Driver, subject: &str, suffix: &str) {
    // The search scrolls the log to the commit, below the rewritten history's window.
    search(app, subject, subject);
    app.wait_until_shows("Update message");
    app.type_into("Summary", suffix);
    app.beat();
    app.click("Update message");
    app.wait_until_shows(&format!("{subject}{suffix}"));
}

/// The fixture of the actions, newest first:
///
/// ```text
/// feat: four   c.txt = c1
/// feat: three  b.txt = b1
/// feat: two    a.txt = a2   ← conflicts once "✨ feat: one" is dropped or applied after it
/// feat: one    a.txt = a1
/// chore: init  a.txt = a0, b.txt = b0
/// ```
fn actions_repo() -> TestRepo {
    let repo = TestRepo::empty();
    repo.write("a.txt", "a0\n");
    repo.run(&["add", "a.txt"]);
    repo.commit("b.txt", "b0\n", "🔧 chore: init");
    repo.commit("a.txt", "a1\n", "✨ feat: one");
    repo.commit("a.txt", "a2\n", "✨ feat: two");
    repo.commit("b.txt", "b1\n", "✨ feat: three");
    repo.commit("c.txt", "c1\n", "✨ feat: four");
    repo
}

fn subjects(repo: &TestRepo) -> String {
    repo.run(&["log", "--format=%s"]).trim().to_owned()
}

fn file_at(repo: &TestRepo, revision: &str, file_name: &str) -> String {
    repo.run(&["show", &format!("{revision}:{file_name}")])
        .trim()
        .to_owned()
}

fn commit_menu(app: &mut impl Driver, subject: &str, item: &str) {
    app.wait_until_shows(subject);
    app.right_click(subject);
    app.click(item);
}

fn wait_for_subjects(app: &mut impl Driver, repo: &TestRepo, expected: &[&str]) {
    let expected = expected.join("\n");
    app.wait_for(
        &format!("the history to become {expected:?}"),
        DEFAULT_WAIT,
        &mut |_| subjects(repo) == expected,
    );
}

/// No rebase in progress, in git nor in the app.
fn expect_no_rebase_left(app: &mut impl Driver, repo: &TestRepo) {
    let rebase_dir = repo.path.join(".git/rebase-merge");
    app.wait_for("the rebase to end", DEFAULT_WAIT, &mut |app| {
        !app.shows(ABORT) && !rebase_dir.exists()
    });
}

fn wait_for_rebase_conflict(app: &mut impl Driver, repo: &TestRepo) {
    app.wait_until_shows(CONTINUE);
    app.beat();
    assert!(repo.path.join(".git/rebase-merge").exists());
}

/// Opens the interactive rebase dialog from `subject`, the oldest commit it offers.
fn open_interactive_rebase(app: &mut impl Driver, subject: &str) {
    commit_menu(app, subject, "Interactive rebase from this commit…");
    app.wait_until_shows(&format!("Action of {subject}"));
    app.beat();
}

pub struct DropCommit(TestRepo);

impl Scenario for DropCommit {
    const NAME: &'static str = "drop-commit";

    fn create() -> Self {
        Self(actions_repo())
    }

    fn repo_path(&self) -> &Path {
        &self.0.path
    }

    fn run(&self, app: &mut impl Driver) {
        let repo = &self.0;
        commit_menu(app, "✨ feat: three", "Drop commit");
        wait_for_subjects(
            app,
            repo,
            &[
                "✨ feat: four",
                "✨ feat: two",
                "✨ feat: one",
                "🔧 chore: init",
            ],
        );
        assert_eq!(file_at(repo, "HEAD", "b.txt"), "b0");
        expect_no_rebase_left(app, repo);
    }
}

pub struct SquashCommit(TestRepo);

impl Scenario for SquashCommit {
    const NAME: &'static str = "squash-commit";

    fn create() -> Self {
        Self(actions_repo())
    }

    fn repo_path(&self) -> &Path {
        &self.0.path
    }

    fn run(&self, app: &mut impl Driver) {
        let repo = &self.0;
        commit_menu(app, "✨ feat: two", "Squash into previous commit…");
        app.wait_until_shows("Squash");
        app.beat();
        app.click("Squash");
        wait_for_subjects(
            app,
            repo,
            &[
                "✨ feat: four",
                "✨ feat: three",
                "✨ feat: one",
                "🔧 chore: init",
            ],
        );
        assert_eq!(file_at(repo, "HEAD~2", "a.txt"), "a2");
        expect_no_rebase_left(app, repo);
    }
}

/// Drops a commit in the interactive rebase dialog.
pub struct InteractiveRebaseDrop(TestRepo);

impl Scenario for InteractiveRebaseDrop {
    const NAME: &'static str = "interactive-rebase-drop";

    fn create() -> Self {
        Self(actions_repo())
    }

    fn repo_path(&self) -> &Path {
        &self.0.path
    }

    fn run(&self, app: &mut impl Driver) {
        let repo = &self.0;
        open_interactive_rebase(app, "✨ feat: two");
        app.click("Action of ✨ feat: three");
        app.wait_until_shows("Drop");
        app.click("Drop");
        app.beat();
        app.click("Rebase");
        wait_for_subjects(
            app,
            repo,
            &[
                "✨ feat: four",
                "✨ feat: two",
                "✨ feat: one",
                "🔧 chore: init",
            ],
        );
        expect_no_rebase_left(app, repo);
    }
}

/// Drops a commit a later one conflicts without, resolves the conflict and continues.
pub struct DropCommitConflict(TestRepo);

impl Scenario for DropCommitConflict {
    const NAME: &'static str = "drop-commit-conflict";

    fn create() -> Self {
        Self(actions_repo())
    }

    fn repo_path(&self) -> &Path {
        &self.0.path
    }

    fn run(&self, app: &mut impl Driver) {
        let repo = &self.0;
        commit_menu(app, "✨ feat: one", "Drop commit");
        wait_for_rebase_conflict(app, repo);

        // Keeps "✨ feat: two"'s side, the commit being replayed.
        app.click("WIP");
        app.wait_until_shows("a.txt");
        app.click("a.txt");
        app.wait_until_shows("Save and mark resolved");
        app.beat();
        app.click("Accept theirs");
        app.beat();
        app.click("Save and mark resolved");
        app.wait_for("the file to be staged", DEFAULT_WAIT, &mut |app| {
            app.shows("Staged files (1)")
        });
        app.press("Escape");
        app.wait_for("the merge editor to close", DEFAULT_WAIT, &mut |app| {
            !app.shows("Save and mark resolved")
        });

        app.click(CONTINUE);
        wait_for_subjects(
            app,
            repo,
            &[
                "✨ feat: four",
                "✨ feat: three",
                "✨ feat: two",
                "🔧 chore: init",
            ],
        );
        assert_eq!(file_at(repo, "HEAD", "a.txt"), "a2");
        expect_no_rebase_left(app, repo);
    }
}

/// Moves a commit before the one it conflicts with in the interactive rebase dialog, then aborts.
pub struct InteractiveRebaseConflictAbort(TestRepo);

impl Scenario for InteractiveRebaseConflictAbort {
    const NAME: &'static str = "interactive-rebase-conflict-abort";

    fn create() -> Self {
        Self(actions_repo())
    }

    fn repo_path(&self) -> &Path {
        &self.0.path
    }

    fn run(&self, app: &mut impl Driver) {
        let repo = &self.0;
        let head_before = repo.head();
        open_interactive_rebase(app, "✨ feat: one");
        app.click("Move ✨ feat: two down");
        app.beat();
        app.click("Rebase");
        wait_for_rebase_conflict(app, repo);

        app.click(ABORT);
        expect_no_rebase_left(app, repo);
        assert_eq!(repo.head(), head_before);
        assert_eq!(
            subjects(repo),
            "✨ feat: four\n✨ feat: three\n✨ feat: two\n✨ feat: one\n🔧 chore: init"
        );
    }
}

pub struct MoveCommitDown(TestRepo);

impl Scenario for MoveCommitDown {
    const NAME: &'static str = "move-commit-down";

    fn create() -> Self {
        Self(actions_repo())
    }

    fn repo_path(&self) -> &Path {
        &self.0.path
    }

    fn run(&self, app: &mut impl Driver) {
        let repo = &self.0;
        commit_menu(app, "✨ feat: three", "Move commit down");
        wait_for_subjects(
            app,
            repo,
            &[
                "✨ feat: four",
                "✨ feat: two",
                "✨ feat: three",
                "✨ feat: one",
                "🔧 chore: init",
            ],
        );
        expect_no_rebase_left(app, repo);
    }
}

/// Stages `contents` in `file_name` behind the app's back, then fixes up `subject` with it from its menu.
fn fixup(app: &mut impl Driver, repo: &TestRepo, file_name: &str, contents: &str, subject: &str) {
    repo.write(file_name, contents);
    repo.run(&["add", file_name]);
    app.wait_until_shows("WIP");
    app.wait_for("the staged change", DEFAULT_WAIT, &mut |app| {
        app.right_click(subject);
        let shown = app.shows("Fixup with the staged changes…");
        if !shown {
            app.press("Escape");
        }
        shown
    });
    app.click("Fixup with the staged changes…");
    app.wait_until_shows("Fixup");
    app.beat();
    app.click("Fixup");
}

pub struct FixupCommit(TestRepo);

impl Scenario for FixupCommit {
    const NAME: &'static str = "fixup-commit";

    fn create() -> Self {
        Self(actions_repo())
    }

    fn repo_path(&self) -> &Path {
        &self.0.path
    }

    fn run(&self, app: &mut impl Driver) {
        let repo = &self.0;
        fixup(app, repo, "b.txt", "b2\n", "✨ feat: three");
        app.wait_for(
            "the fixup in \"✨ feat: three\"",
            DEFAULT_WAIT,
            &mut |_| file_at(repo, "HEAD~1", "b.txt") == "b2",
        );
        assert_eq!(
            subjects(repo),
            "✨ feat: four\n✨ feat: three\n✨ feat: two\n✨ feat: one\n🔧 chore: init"
        );
        assert_eq!(repo.run(&["status", "--porcelain"]), "");
        expect_no_rebase_left(app, repo);
    }
}

/// Fixes up a commit with a change a later one conflicts with, then aborts: the fixup commit stays.
pub struct FixupConflictAbort(TestRepo);

impl Scenario for FixupConflictAbort {
    const NAME: &'static str = "fixup-conflict-abort";

    fn create() -> Self {
        Self(actions_repo())
    }

    fn repo_path(&self) -> &Path {
        &self.0.path
    }

    fn run(&self, app: &mut impl Driver) {
        let repo = &self.0;
        fixup(app, repo, "a.txt", "a3\n", "✨ feat: one");
        wait_for_rebase_conflict(app, repo);

        app.click(ABORT);
        expect_no_rebase_left(app, repo);
        assert_eq!(
            subjects(repo),
            "fixup! ✨ feat: one\n✨ feat: four\n✨ feat: three\n✨ feat: two\n✨ feat: one\n🔧 chore: init"
        );
    }
}
