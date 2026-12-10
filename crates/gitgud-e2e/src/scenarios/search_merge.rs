//! Port of `e2e/search-merge.spec.ts`: the log search by keyword, SHA and author, the git command history, and
//! a merge conflict resolved in the merge editor.

use std::path::Path;

use super::Scenario;
use crate::demo_repo::DemoRepos;
use crate::driver::{DEFAULT_WAIT, Driver};

const SEARCH_FIELD: &str = "Search…";
const HISTORY_TITLE: &str = "Git command history";
const SAVE: &str = "Save and mark resolved";

/// Searches `query` in a fresh search bar: Enter selects the first match, Esc closes the bar.
pub(super) fn search(app: &mut impl Driver, query: &str, expected_row: &str) {
    app.press("ctrl+f");
    app.type_into(SEARCH_FIELD, query);
    app.press("Enter");
    app.wait_for(
        &format!("`{query}` to select its commit"),
        DEFAULT_WAIT,
        &mut |app| app.selected() == [expected_row],
    );
    app.beat();
    app.press("Escape");
    app.wait_for("the search to close", DEFAULT_WAIT, &mut |app| {
        !app.shows(SEARCH_FIELD)
    });
}

pub struct LogSearch(DemoRepos);

impl Scenario for LogSearch {
    const NAME: &'static str = "log-search";

    fn create() -> Self {
        Self(DemoRepos::create())
    }

    fn repo_path(&self) -> &Path {
        &self.0.base
    }

    fn run(&self, app: &mut impl Driver) {
        let repos = &self.0;
        app.wait_until_shows("✨ feat: add base styles");

        search(
            app,
            "keyboard",
            "✨ feat: add Enter/Escape keyboard shortcuts",
        );
        let sha = repos.git(&["log", "-1", "--format=%h", "--grep=base styles"]);
        search(app, &sha, "✨ feat: add base styles");
        // The newest commit by the author, the working tree's row aside.
        let newest_subject = repos.git(&["log", "-1", "--all", "--format=%s", "--author=Demo Dev"]);
        search(app, "Demo Dev", &newest_subject);

        app.press("ctrl+shift+h");
        app.wait_until_shows(HISTORY_TITLE);
        app.beat();
        app.press("Escape");
        app.wait_for("the command history to close", DEFAULT_WAIT, &mut |app| {
            !app.shows(HISTORY_TITLE)
        });
    }
}

pub struct MergeEditor(DemoRepos);

impl Scenario for MergeEditor {
    const NAME: &'static str = "merge-editor";

    fn create() -> Self {
        Self(DemoRepos::create())
    }

    fn repo_path(&self) -> &Path {
        &self.0.conflict
    }

    fn run(&self, app: &mut impl Driver) {
        app.wait_until_shows("WIP");
        app.click("WIP");
        app.wait_until_shows("Conflicted files (1)");
        app.click("styles.css");
        app.wait_until_shows(SAVE);
        app.beat();

        app.click("Ours then theirs");
        app.beat();
        app.click(SAVE);
        let conflict = &self.0.conflict;
        app.wait_for("the file to be resolved", DEFAULT_WAIT, &mut |_| {
            gitgud_git::test_repo::git_in(conflict, &["diff", "--name-only", "--diff-filter=U"])
                .trim()
                .is_empty()
        });
        app.press("Escape");
        app.wait_for("the merge editor to close", DEFAULT_WAIT, &mut |app| {
            !app.shows(SAVE)
        });

        let styles = std::fs::read_to_string(conflict.join("styles.css")).unwrap();
        assert!(!styles.contains("<<<<<<<"), "markers left in:\n{styles}");
        let ours = styles.find("stable build v1.1").expect("ours kept");
        let theirs = styles.find("dark-mode edition v2.0").expect("theirs kept");
        assert!(ours < theirs);
    }
}
