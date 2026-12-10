//! Quests 1 to 3 and 9: a first commit, a branch, a stash, and syncing with a remote.

use std::path::Path;

use gitgud_git::test_repo::{TestRepo, git_in};
use tempfile::TempDir;

use super::{
    commit_everything, commit_files, git, menu_item, open_shop, quest, shop, stage_all, subject_of,
    wait_for_branch, wait_for_git, write_files,
};
use crate::driver::{DEFAULT_WAIT, Driver};
use crate::scenarios::Scenario;

quest!(
    FirstCommit,
    "01-first-commit",
    first_commit_repo(),
    first_commit
);

fn first_commit_repo() -> TestRepo {
    let repo = TestRepo::empty();
    commit_files(
        &repo,
        &[
            (
                "README.md",
                "# Potion shop\n\nSells potions to adventurers.\n",
            ),
            ("shop.js", &shop(&[("health", 10)])),
        ],
        "🔧 chore: open the potion shop",
    );
    repo
}

/// Stages the working tree's edits into the index, then commits them.
fn first_commit(repo: &TestRepo, app: &mut impl Driver) {
    app.wait_until_shows("🔧 chore: open the potion shop");
    // Edits made once the app is open, so the watcher shows them arriving.
    write_files(
        repo,
        &[
            ("shop.js", &shop(&[("health", 10), ("mana", 15)])),
            ("recipes.md", "# Recipes\n\n- mana: blue herb + moonwater\n"),
        ],
    );
    app.wait_until_shows("WIP");
    app.beat();
    app.click("WIP");
    app.wait_until_shows("Stage all");
    app.annotate("WIP", "Your edits, not committed yet\nthe working tree");

    app.click("shop.js");
    app.beat();
    app.annotate("shop.js", "What changed in shop.js");

    app.annotate("Stage all", "Stage: pick what goes\ninto the next commit");
    stage_all(app, repo);
    app.annotate(
        "Staged files (2)",
        "The index (staging area)\nholds the next commit",
    );

    app.type_into("Summary", "✨ feat: sell mana potions");
    app.annotate(
        "Commit staged changes",
        "Commit: a snapshot\nwith a message",
    );
    app.click("Commit staged changes");
    app.wait_until_shows("✨ feat: sell mana potions");
    app.annotate(
        "✨ feat: sell mana potions",
        "Your first commit\nHEAD points to it",
    );
    assert_eq!(git(repo, &["status", "--porcelain"]), "");
}

quest!(Branch, "02-branch", open_shop(), branch);

/// Creates a branch, then commits on it: the branch moves, main stays.
fn branch(repo: &TestRepo, app: &mut impl Driver) {
    app.wait_until_shows("📝 docs: opening hours");
    app.annotate("main", "A branch is a label\non a commit");

    menu_item(app, "main", "Create branch here", "A new branch, here");
    app.wait_until_shows("Confirm");
    app.type_text("feature/mana");
    app.beat();
    app.click("Confirm");
    wait_for_branch(app, repo, "feature/mana");
    app.wait_until_shows("mana");
    app.annotate("mana", "Checked out:\nHEAD now follows feature/mana");

    repo.write("shop.js", &shop(&[("health", 10), ("mana", 10)]));
    commit_everything(app, repo, "✨ feat: sell mana potions");
    app.annotate("✨ feat: sell mana potions", "feature/mana moved forward…");
    app.annotate("main", "…main stayed behind");
    assert_eq!(subject_of(repo, "main"), "📝 docs: opening hours");
}

quest!(Stash, "03-stash", stash_repo(), stash);

fn stash_repo() -> TestRepo {
    let repo = open_shop();
    repo.run(&["switch", "-q", "-c", "feature/mana"]);
    commit_files(
        &repo,
        &[("shop.js", &shop(&[("health", 10), ("mana", 10)]))],
        "✨ feat: sell mana potions",
    );
    repo
}

/// Puts half-done work aside to fix main, then takes it back.
fn stash(repo: &TestRepo, app: &mut impl Driver) {
    app.wait_until_shows("✨ feat: sell mana potions");
    repo.write("shop.js", &shop(&[("health", 10), ("mana", 15)]));
    app.wait_until_shows("WIP");
    app.annotate("WIP", "Half-done work on feature/mana");
    app.annotate("main", "Urgent: main needs a fix now");

    app.annotate("Stash", "Stash: put your edits aside");
    app.click("Stash");
    app.wait_for("the edits to be stashed", DEFAULT_WAIT, &mut |app| {
        !app.shows("WIP")
    });
    app.annotate("Stashes", "Safe in a stash,\nthe working tree is clean");

    menu_item(app, "main", "Checkout main", "Switch to main");
    wait_for_branch(app, repo, "main");
    app.beat();
    repo.write(
        "README.md",
        "# Potion shop\n\nSells potions to adventurers.\n\nOpen from dawn to dusk, every day.\n",
    );
    commit_everything(app, repo, "🐛 fix: open every day");
    app.annotate("🐛 fix: open every day", "Fixed on main");

    menu_item(app, "mana", "Checkout feature/mana", "Back to feature/mana");
    wait_for_branch(app, repo, "feature/mana");
    app.beat();
    app.annotate("Pop", "Pop: take the stash back");
    app.click("Pop");
    app.wait_until_shows("WIP");
    assert!(git(repo, &["status", "--porcelain"]).contains("shop.js"));
    app.annotate(
        "WIP",
        "Your half-done work is back,\nright where you left it",
    );
}

/// Pushes to origin, fetches a teammate's commit, then pulls it.
pub struct Remote {
    repo: TestRepo,
    origin: TempDir,
}

impl Scenario for Remote {
    const NAME: &'static str = "09-remote";

    fn create() -> Self {
        let origin = tempfile::tempdir().unwrap();
        git_in(origin.path(), &["init", "-q", "--bare", "-b", "main"]);
        let repo = open_shop();
        repo.run(&["remote", "add", "origin", &origin.path().to_string_lossy()]);
        repo.run(&["push", "-q", "-u", "origin", "main"]);
        commit_files(
            &repo,
            &[("shop.js", &shop(&[("health", 10), ("mana", 10)]))],
            "✨ feat: sell mana potions",
        );
        Self { repo, origin }
    }

    fn repo_path(&self) -> &Path {
        &self.repo.path
    }

    fn run(&self, app: &mut impl Driver) {
        let Self { repo, origin } = self;
        app.wait_until_shows("✨ feat: sell mana potions");
        app.annotate("main", "main has a commit\norigin (the remote) hasn't");

        app.annotate("Push", "Push: upload your commits");
        app.click("Push");
        wait_for_git(
            app,
            repo,
            &["rev-parse", "origin/main"],
            &git(repo, &["rev-parse", "main"]),
        );
        app.beat();
        app.annotate(
            "✨ feat: sell mana potions",
            "origin/main caught up:\nthe upstream of main",
        );

        teammate_pushes(origin.path());
        app.annotate(
            "Fetch",
            "A teammate pushed…\nFetch: download, touch nothing",
        );
        // Fetch waits for the push's refresh.
        app.wait_until_enabled("Fetch");
        app.click("Fetch");
        app.wait_until_shows("📝 docs: list the potions");
        assert_eq!(subject_of(repo, "main"), "✨ feat: sell mana potions");
        app.annotate(
            "📝 docs: list the potions",
            "origin/main is ahead now\nyour main and files didn't move",
        );

        app.annotate("Pull", "Pull = fetch + merge");
        app.click("Pull");
        wait_for_git(
            app,
            repo,
            &["log", "-1", "--format=%s"],
            "📝 docs: list the potions",
        );
        app.beat();
        app.annotate("main", "main fast-forwarded\nto the teammate's commit");
    }
}

/// A teammate's clone pushes a commit to `origin`.
fn teammate_pushes(origin: &Path) {
    let clone = tempfile::tempdir().unwrap();
    git_in(
        clone.path(),
        &["clone", "-q", &origin.to_string_lossy(), "."],
    );
    std::fs::write(clone.path().join("POTIONS.md"), "- health\n- mana\n").unwrap();
    git_in(clone.path(), &["add", "-A"]);
    git_in(
        clone.path(),
        &[
            "-c",
            "user.name=Grace Hopper",
            "-c",
            "user.email=grace@gitgud.dev",
            "commit",
            "-q",
            "-m",
            "📝 docs: list the potions",
        ],
    );
    git_in(clone.path(), &["push", "-q", "origin", "main"]);
}
