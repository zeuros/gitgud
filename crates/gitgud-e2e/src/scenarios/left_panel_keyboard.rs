//! Port of `e2e/left-panel-keyboard.spec.ts`: the left panel's branch tree, driven from the keyboard.

use std::path::Path;

use super::Scenario;
use crate::demo_repo::DemoRepos;
use crate::driver::{DEFAULT_WAIT, Driver};

/// The rows of the local branches section.
const LOCAL_ROWS: [&str; 8] = [
    "Local",
    "experiment",
    "local-storage",
    "feature",
    "dark-mode",
    "main",
    "prototype",
    "canvas-ui",
];

/// The tree row the keyboard is on: the one selected row that isn't a commit.
fn focused_row(app: &mut impl Driver) -> Option<String> {
    app.selected()
        .into_iter()
        .find(|label| LOCAL_ROWS.contains(&label.as_str()))
}

fn press_to(app: &mut impl Driver, keys: &str, expected_row: &str) {
    app.press(keys);
    app.wait_for(
        &format!("`{expected_row}` focused after {keys}"),
        DEFAULT_WAIT,
        &mut |app| focused_row(app).as_deref() == Some(expected_row),
    );
}

pub struct LeftPanelKeyboard(DemoRepos);

impl Scenario for LeftPanelKeyboard {
    const NAME: &'static str = "left-panel-keyboard";

    fn create() -> Self {
        Self(DemoRepos::create())
    }

    fn repo_path(&self) -> &Path {
        &self.0.base
    }

    fn run(&self, app: &mut impl Driver) {
        app.wait_until_shows("dark-mode");
        // A click focuses the tree.
        app.click("main");

        // Moves the focus between rows.
        press_to(app, "Home", "Local");
        press_to(app, "ArrowDown", "experiment");
        press_to(app, "ArrowDown", "local-storage");
        press_to(app, "ArrowDown", "feature");
        press_to(app, "ArrowUp", "local-storage");

        // Left goes to the parent, then collapses it; Right expands it, then goes to its first child.
        press_to(app, "ArrowLeft", "experiment");
        app.press("ArrowLeft");
        assert_eq!(app.count("local-storage"), 0);
        app.press("ArrowRight");
        assert_eq!(app.count("local-storage"), 1);
        press_to(app, "ArrowRight", "local-storage");

        // Space selects the focused branch, its tip in the log (Enter checks it out).
        app.press("Space");
        app.wait_for("the branch tip selected", DEFAULT_WAIT, &mut |app| {
            app.selected()
                .contains(&"🧪 experiment: add clear storage function".to_owned())
        });
        assert_eq!(focused_row(app).as_deref(), Some("local-storage"));
    }
}
