//! Port of `e2e/videos/quests/`: the videos of the website's quests, one git idea each on a potion shop's
//! repository, recorded by `cargo xtask website`.

use gitgud_git::test_repo::{TestRepo, git_in};

use crate::driver::{DEFAULT_WAIT, Driver};

mod agents;
mod basics;
mod combining;
mod rewriting;

pub use agents::{LordReflog, WorktreeAgent};
pub use basics::{Branch, FirstCommit, Remote, Stash};
pub use combining::{CherryPick, FastForward, Merge, MergeConflict, Rebase};
pub use rewriting::{Fixup, ReorderConflict, Reword, Squash, Undo};

/// A quest on a repository its `fixture` builds, played by `play(repo, app)`.
macro_rules! quest {
    ($quest:ident, $name:literal, $fixture:expr, $play:ident) => {
        pub struct $quest(gitgud_git::test_repo::TestRepo);

        impl $crate::scenarios::Scenario for $quest {
            const NAME: &'static str = $name;

            fn create() -> Self {
                Self($fixture)
            }

            fn repo_path(&self) -> &std::path::Path {
                &self.0.path
            }

            fn run(&self, app: &mut impl $crate::driver::Driver) {
                $play(&self.0, app)
            }
        }
    };
}
use quest;

/// The shop's code, selling the potions at their price in gold.
fn shop(prices: &[(&str, u32)]) -> String {
    let lines: String = prices
        .iter()
        .map(|(potion, price)| format!("  {potion}: {price},\n"))
        .collect();
    format!("export const prices = {{\n{lines}}};\n")
}

fn write_files(repo: &TestRepo, files: &[(&str, &str)]) {
    for (file, contents) in files {
        repo.write(file, contents);
    }
}

fn commit_files(repo: &TestRepo, files: &[(&str, &str)], message: &str) {
    write_files(repo, files);
    repo.run(&["add", "-A"]);
    repo.run(&["commit", "-q", "-m", message]);
}

/// The shop's first commits, on `main`, which most quests start from.
fn open_shop() -> TestRepo {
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
    commit_files(
        &repo,
        &[(
            "README.md",
            "# Potion shop\n\nSells potions to adventurers.\n\nOpen from dawn to dusk.\n",
        )],
        "📝 docs: opening hours",
    );
    repo
}

/// `feature/mana`'s two commits on the shop, from `main`, which it then leaves checked out.
fn sell_mana(repo: &TestRepo) {
    repo.run(&["switch", "-q", "-c", "feature/mana"]);
    commit_files(
        repo,
        &[("shop.js", &shop(&[("health", 10), ("mana", 10)]))],
        "✨ feat: sell mana potions",
    );
    commit_files(
        repo,
        &[("shop.js", &shop(&[("health", 10), ("mana", 15)]))],
        "✨ feat: mana costs more",
    );
}

/// main and feature/mana each have a commit the other lacks, without conflict; main checked out.
fn diverged_shop() -> TestRepo {
    let repo = open_shop();
    sell_mana(&repo);
    repo.run(&["switch", "-q", "main"]);
    commit_files(
        &repo,
        &[(
            "README.md",
            "# Potion shop\n\nSells potions to adventurers.\n\nOpen from dawn till dusk.\n",
        )],
        "🐛 fix: typo in the README",
    );
    repo
}

/// What `git args` prints in `repo`, trimmed.
fn git(repo: &TestRepo, args: &[&str]) -> String {
    git_in(&repo.path, args).trim().to_string()
}

/// Waits until `git args` prints `expected`.
fn wait_for_git(app: &mut impl Driver, repo: &TestRepo, args: &[&str], expected: &str) {
    app.wait_for(
        &format!("`git {}` to print `{expected}`", args.join(" ")),
        DEFAULT_WAIT,
        &mut |_| git(repo, args) == expected,
    );
}

/// The subject of the commit `revision` names.
fn subject_of(repo: &TestRepo, revision: &str) -> String {
    git(repo, &["log", "-1", "--format=%s", revision])
}

fn wait_for_branch(app: &mut impl Driver, repo: &TestRepo, branch_name: &str) {
    wait_for_git(app, repo, &["branch", "--show-current"], branch_name);
}

/// Opens the working tree, stages everything in it and commits it as `summary`.
fn commit_everything(app: &mut impl Driver, repo: &TestRepo, summary: &str) {
    app.wait_until_shows("WIP");
    app.click("WIP");
    app.wait_until_shows("Stage all");
    app.beat();
    stage_all(app, repo);
    app.type_into("Summary", summary);
    app.beat();
    app.wait_until_enabled("Commit staged changes");
    app.click("Commit staged changes");
    wait_for_git(app, repo, &["log", "-1", "--format=%s"], summary);
    app.wait_until_shows(summary);
}

/// Clicks Stage all and waits for git to see everything staged.
fn stage_all(app: &mut impl Driver, repo: &TestRepo) {
    app.click("Stage all");
    app.wait_for("the files to be staged", DEFAULT_WAIT, &mut |_| {
        is_everything_staged(repo)
    });
    app.beat();
}

fn is_everything_staged(repo: &TestRepo) -> bool {
    // Without the index lock git status takes, which would fail the app's git add.
    let status = git_in(
        &repo.path,
        &["--no-optional-locks", "status", "--porcelain"],
    );
    !status.is_empty() && status.lines().all(|line| line.as_bytes()[1] == b' ')
}

/// Opens the conflicted `file` in the merge editor from the working tree.
fn open_merge_editor(app: &mut impl Driver, file: &str) {
    app.click("WIP");
    app.wait_until_shows(file);
    app.click(file);
    app.wait_until_shows("Save and mark resolved");
    app.beat();
}

/// Saves the merge editor's result, waits for git to see the file resolved, then closes the editor.
fn save_merge_result(app: &mut impl Driver, repo: &TestRepo) {
    app.click("Save and mark resolved");
    app.wait_for("the file to be resolved", DEFAULT_WAIT, &mut |_| {
        git(repo, &["diff", "--name-only", "--diff-filter=U"]).is_empty()
    });
    // The editor stays open on the saved file until Esc.
    app.press("Escape");
    app.wait_for("the merge editor to close", DEFAULT_WAIT, &mut |app| {
        !app.shows("Save and mark resolved")
    });
}

/// Waits for the merge or rebase to stop on a conflict.
fn wait_for_conflict(app: &mut impl Driver, repo: &TestRepo) {
    app.wait_for("a conflict", DEFAULT_WAIT, &mut |app| {
        app.shows("Continue") && !git(repo, &["diff", "--name-only", "--diff-filter=U"]).is_empty()
    });
    app.beat();
}

/// Right-clicks the widget `label`, then clicks `item` in its menu, pointing at it with `caption` first.
fn menu_item(app: &mut impl Driver, label: &str, item: &str, caption: &str) {
    app.right_click(label);
    app.wait_until_shows(item);
    app.annotate(item, caption);
    app.click(item);
}
