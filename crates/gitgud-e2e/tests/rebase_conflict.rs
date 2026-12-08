//! Port of `e2e/rebase-conflict.spec.ts`: rebasing main onto a branch that edits the same line, resolved in the
//! merge editor or aborted.

use gitgud_e2e::driver::{DEFAULT_WAIT, Driver};
use gitgud_e2e::headless::Headless;
use gitgud_git::test_repo::TestRepo;

const CONTINUE: &str = "\u{f04b}  Continue";
const ABORT: &str = "\u{f00d}  Abort";

/// Two branches that both edit the line of `app.js`, so rebasing `main` onto `feature` conflicts.
fn conflicting_repo() -> TestRepo {
    let repo = TestRepo::empty();
    repo.commit(
        "app.js",
        "const version = 'base';\n",
        "feat: initial commit",
    );
    repo.run(&["checkout", "-q", "-b", "feature"]);
    repo.commit(
        "app.js",
        "const version = 'feature';\n",
        "feat: feature version",
    );
    repo.run(&["checkout", "-q", "main"]);
    repo.commit("app.js", "const version = 'main';\n", "feat: main version");
    repo
}

/// Starts the rebase from the branch's menu and waits for it to stop on the conflict.
fn rebase_main_onto_feature(app: &mut Headless) {
    app.wait_until_shows("feat: main version");
    app.right_click("feature");
    app.click("Rebase main onto feature");
    app.wait_until_shows(CONTINUE);
}

#[test]
fn resolves_the_conflict_in_the_merge_editor_and_continues() {
    let repo = conflicting_repo();
    let mut app = Headless::open(&repo.path);
    rebase_main_onto_feature(&mut app);

    // The conflicted file opens the merge editor.
    app.click("WIP");
    app.wait_until_shows("app.js");
    app.click("app.js");
    app.wait_until_shows("Save and mark resolved");

    // Takes the commit being replayed: the upstream's side would leave nothing to continue, only to skip.
    app.click("Accept theirs");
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
        "feat: main version\nfeat: feature version\nfeat: initial commit"
    );
    assert_eq!(
        std::fs::read_to_string(repo.path.join("app.js")).unwrap(),
        "const version = 'main';\n"
    );
}

#[test]
fn aborting_restores_the_branch_without_conflicts() {
    let repo = conflicting_repo();
    let main_before = repo.head();
    let mut app = Headless::open(&repo.path);
    rebase_main_onto_feature(&mut app);

    app.click(ABORT);
    app.wait_for("the rebase to end", DEFAULT_WAIT, &mut |app| {
        !app.shows(ABORT)
    });
    assert_eq!(repo.head(), main_before);
    assert_eq!(repo.run(&["status", "--porcelain"]).trim(), "");
}
