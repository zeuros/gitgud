//! Port of `e2e/worktrees.spec.ts`: the worktrees listed, one created from the dialog, switching to a linked
//! worktree and back, and removing one.

use std::path::Path;

use super::Scenario;
use crate::demo_repo::DemoRepos;
use crate::driver::{DEFAULT_WAIT, Driver};

/// The folder of the linked worktree on `feature/dark-mode`, beside the repository.
const DARK_MODE_FOLDER: &str = "dark-mode-worktree";

pub struct Worktrees(DemoRepos);

impl Worktrees {
    fn worktree_count(&self) -> usize {
        self.0
            .git(&["worktree", "list", "--porcelain"])
            .lines()
            .filter(|line| line.starts_with("worktree "))
            .count()
    }
}

impl Scenario for Worktrees {
    const NAME: &'static str = "worktrees";

    fn create() -> Self {
        let repos = DemoRepos::create();
        let folder = repos.base.with_file_name(DARK_MODE_FOLDER);
        repos.git(&[
            "worktree",
            "add",
            "-q",
            &folder.to_string_lossy(),
            "feature/dark-mode",
        ]);
        Self(repos)
    }

    fn repo_path(&self) -> &Path {
        &self.0.base
    }

    fn run(&self, app: &mut impl Driver) {
        // The main worktree, the demo's linked one and the one added above, each named after its branch.
        app.wait_until_shows("experiment/local-storage");
        assert!(app.shows("feature/dark-mode"));
        assert_eq!(app.count("main"), 2);
        assert!(app.shows("On main"));

        // Creating one on an existing branch, renamed in the dialog to a new branch.
        app.right_click("Worktrees");
        app.click("Create worktree");
        app.click("Reference to check out");
        app.click("prototype/canvas-ui");
        app.type_into("Worktree branch to create", "");
        app.press("ctrl+a");
        app.type_into("Worktree branch to create", "wt/canvas");
        app.beat();
        app.click("Create worktree");
        app.wait_for("the new worktree", DEFAULT_WAIT, &mut |_| {
            self.worktree_count() == 4
        });
        app.wait_until_shows("wt/canvas");

        // Double-clicking a linked worktree opens it in the same tab.
        let tab_count = app.count("Close");
        app.double_click("feature/dark-mode");
        app.wait_until_shows(&format!("Linked worktree {DARK_MODE_FOLDER}"));
        app.wait_until_shows("On feature/dark-mode");
        assert_eq!(app.count("Close"), tab_count);

        // main is checked out in the main worktree: its menu switches there and can't delete it.
        app.right_click("main");
        app.wait_until_shows("Switch to worktree demo-base");
        app.click("Delete main");
        assert!(!app.shows("Delete main?"));
        app.press("Escape");
        app.beat();

        // Double-clicking it goes back.
        app.double_click("main");
        app.wait_until_shows("On main");
        assert!(!app.shows(&format!("Linked worktree {DARK_MODE_FOLDER}")));
        assert_eq!(app.count("Close"), tab_count);

        // Removing the one created.
        app.right_click("wt/canvas");
        app.click("Remove this worktree");
        app.wait_until_shows("Remove worktree canvas?");
        app.beat();
        app.click("Remove");
        app.wait_for("the worktree removed", DEFAULT_WAIT, &mut |_| {
            self.worktree_count() == 3
        });
        app.wait_for("its row gone", DEFAULT_WAIT, &mut |app| {
            !app.shows("wt/canvas")
        });
    }
}
