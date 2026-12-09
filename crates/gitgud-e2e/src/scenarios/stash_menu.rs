//! Port of `e2e/stash-menu.spec.ts`: the stash menu drops the stash clicked, not the latest.

use std::io::Write;
use std::path::Path;

use super::Scenario;
use crate::demo_repo::DemoRepos;
use crate::driver::{DEFAULT_WAIT, Driver};

pub struct StashMenu(DemoRepos);

impl StashMenu {
    fn stash_subjects(&self) -> Vec<String> {
        self.0
            .git(&["stash", "list", "--format=%s"])
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

/// Drops the stash labelled `label` from its menu and waits for the stash list to be `expected`.
fn drop_stash(app: &mut impl Driver, scenario: &StashMenu, label: &str, expected: &[&str]) {
    app.right_click(label);
    app.click("Drop stash");
    app.wait_until_shows("Drop stash?");
    app.beat();
    app.click("Drop");
    app.wait_for(&format!("{label} dropped"), DEFAULT_WAIT, &mut |_| {
        scenario.stash_subjects() == expected
    });
    // The log and the stash list refresh apart: a stash row's menu needs both.
    app.wait_for(&format!("{label} gone"), DEFAULT_WAIT, &mut |app| {
        !app.shows(label)
    });
}

impl Scenario for StashMenu {
    const NAME: &'static str = "stash-menu";

    fn create() -> Self {
        let repos = DemoRepos::create();
        // Staged, so each stash has its own index commit, which is the commit its log row shows.
        for name in ["stash-a", "stash-b", "stash-c"] {
            let mut readme = std::fs::OpenOptions::new()
                .append(true)
                .open(repos.base.join("README.md"))
                .unwrap();
            writeln!(readme, "{name}").unwrap();
            repos.git(&["add", "README.md"]);
            repos.git(&["stash", "push", "-q", "-m", name]);
        }
        Self(repos)
    }

    fn repo_path(&self) -> &Path {
        &self.0.base
    }

    fn run(&self, app: &mut impl Driver) {
        // Listed in the left panel and the log, which load apart.
        app.wait_for("the stashes listed twice", DEFAULT_WAIT, &mut |app| {
            app.count("On main: stash-b") == 2
        });

        // From the left panel, which lists before the log: stash@{1}.
        drop_stash(
            app,
            self,
            "On main: stash-b",
            &["On main: stash-c", "On main: stash-a"],
        );

        // From the log, the Stashes section collapsed so only the log row is left.
        app.wait_for("the stash list refreshed", DEFAULT_WAIT, &mut |app| {
            app.count("On main: stash-a") == 2
        });
        app.click("Stashes");
        app.wait_for("the stashes to collapse", DEFAULT_WAIT, &mut |app| {
            app.count("On main: stash-a") == 1
        });
        drop_stash(app, self, "On main: stash-a", &["On main: stash-c"]);
    }
}
