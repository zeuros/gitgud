//! Port of `e2e/rebase-conflict.spec.ts`: rebasing main onto a branch that edits the same line, resolved in the
//! merge editor or aborted.

use std::path::Path;

use gitgud_git::test_repo::TestRepo;

use super::Scenario;
use crate::driver::{DEFAULT_WAIT, Driver};

const CONTINUE: &str = "Continue";
const ABORT: &str = "Abort";

/// Two branches that both edit the line of `app.js`, so rebasing `main` onto `feature` conflicts.
fn conflicting_repo() -> TestRepo {
    let repo = TestRepo::empty();
    repo.commit(
        "app.js",
        "const version = 'base';\n",
        "✨ feat: initial commit",
    );
    repo.run(&["checkout", "-q", "-b", "feature"]);
    repo.commit(
        "app.js",
        "const version = 'feature';\n",
        "✨ feat: feature version",
    );
    repo.run(&["checkout", "-q", "main"]);
    repo.commit(
        "app.js",
        "const version = 'main';\n",
        "✨ feat: main version",
    );
    repo
}

/// Starts the rebase from the branch's menu and waits for it to stop on the conflict.
fn rebase_main_onto_feature(app: &mut impl Driver) {
    app.wait_until_shows("✨ feat: main version");
    app.right_click("feature");
    app.click("Rebase main onto feature");
    app.wait_until_shows(CONTINUE);
    app.beat();
}

pub struct RebaseConflictResolve(TestRepo);

impl Scenario for RebaseConflictResolve {
    const NAME: &'static str = "rebase-conflict-resolve";

    fn create() -> Self {
        Self(conflicting_repo())
    }

    fn repo_path(&self) -> &Path {
        &self.0.path
    }

    fn run(&self, app: &mut impl Driver) {
        let repo = &self.0;
        rebase_main_onto_feature(app);

        // The conflicted file opens the merge editor.
        app.click("WIP");
        app.wait_until_shows("app.js");
        app.click("app.js");
        app.wait_until_shows("Save and mark resolved");
        app.beat();

        // Takes the commit being replayed: the upstream's side would leave nothing to continue, only to skip.
        app.click("Accept theirs");
        app.beat();
        app.click("Save and mark resolved");
        app.wait_for("the file to be staged", DEFAULT_WAIT, &mut |app| {
            app.shows("Staged files (1)")
        });
        // The editor stays open on the saved file until Esc.
        app.press("Escape");
        app.wait_for("the merge editor to close", DEFAULT_WAIT, &mut |app| {
            !app.shows("Save and mark resolved")
        });

        app.click(CONTINUE);
        app.wait_for("the rebase to end", DEFAULT_WAIT, &mut |app| {
            !app.shows(CONTINUE)
        });
        assert_eq!(
            repo.run(&["log", "--format=%s", "main"]).trim(),
            "✨ feat: main version\n✨ feat: feature version\n✨ feat: initial commit"
        );
        assert_eq!(
            std::fs::read_to_string(repo.path.join("app.js")).unwrap(),
            "const version = 'main';\n"
        );
    }
}

pub struct RebaseConflictAbort(TestRepo);

impl Scenario for RebaseConflictAbort {
    const NAME: &'static str = "rebase-conflict-abort";

    fn create() -> Self {
        Self(conflicting_repo())
    }

    fn repo_path(&self) -> &Path {
        &self.0.path
    }

    fn run(&self, app: &mut impl Driver) {
        let repo = &self.0;
        let main_before = repo.head();
        rebase_main_onto_feature(app);

        app.click(ABORT);
        app.wait_for("the rebase to end", DEFAULT_WAIT, &mut |app| {
            !app.shows(ABORT)
        });
        assert_eq!(repo.head(), main_before);
        assert_eq!(repo.run(&["status", "--porcelain"]).trim(), "");
    }
}
