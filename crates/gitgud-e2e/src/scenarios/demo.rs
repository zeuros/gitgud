//! Port of `e2e/videos/demo-recording.spec.ts`: the captioned tour of the app the website shows, the commit graph,
//! diffs, a branch's menu, staging a single line and committing it.

use std::path::Path;
use std::time::Duration;

use super::Scenario;
use crate::demo_repo::DemoRepos;
use crate::driver::{DEFAULT_WAIT, Driver};

/// The diff view's Inline button, shown once a text diff is loaded.
pub(super) const INLINE: &str = "\u{f036} Inline";

pub struct Demo(DemoRepos);

impl Scenario for Demo {
    const NAME: &'static str = "demo";

    fn create() -> Self {
        Self(DemoRepos::create())
    }

    fn repo_path(&self) -> &Path {
        &self.0.base
    }

    fn run(&self, app: &mut impl Driver) {
        app.wait_until_shows("✨ feat: dark mode CSS with custom properties");
        app.annotate(
            "✨ feat: theme toggle with localStorage persistence",
            "Your whole history at a glance\nBranches, tags & stashes",
        );

        // A commit's diff, then another's.
        open_diff(
            app,
            "✨ feat: dark mode CSS with custom properties",
            "styles.css",
        );
        app.annotate(
            INLINE,
            "Syntax highlighted diffs\nSide by side, inline or by hunk",
        );
        app.press("Escape");
        open_diff(app, "✨ feat: implement add, delete and toggle", "app.js");
        app.beat();
        app.press("Escape");

        app.right_click("dark-mode");
        app.annotate(
            "Merge feature/dark-mode into main",
            "Right-click any branch\nRebase, merge or cherry-pick",
        );
        app.press("Escape");

        // The working tree, then one line of it staged from the diff's menu.
        app.click("WIP");
        app.wait_until_shows("Unstaged files (2)");
        app.annotate(
            "Unstaged files (2)",
            "Live working directory\nUpdates the moment you save",
        );
        app.click("app.js");
        app.wait_until_shows(INLINE);
        // The cursor on the added `// WIP: filter bar`, seven lines above the file's end.
        app.click("Modified");
        app.press("ctrl+End");
        for _ in 0..7 {
            app.press("ArrowUp");
        }
        app.right_click("Modified");
        app.annotate(
            "Stage this line",
            "Stage line by line\nRight-click inside the diff",
        );
        app.click("Stage this line");
        app.wait_until_shows("Staged files (1)");
        let staged = self.0.git(&["diff", "--cached", "--unified=0"]);
        let added: Vec<&str> = staged
            .lines()
            .filter(|line| line.starts_with('+') && !line.starts_with("+++"))
            .collect();
        assert_eq!(added, ["+// WIP: filter bar"]);
        app.annotate(
            "Staged files (1)",
            "That line is now staged\nCommit whenever you're ready",
        );

        let summary = "💨 feat(gitting-gud): yeehaaa";
        app.type_into("Summary", summary);
        app.beat();
        app.wait_until_enabled("Commit staged changes");
        app.click("Commit staged changes");
        app.wait_for("the commit", DEFAULT_WAIT, &mut |_| {
            self.0.git(&["log", "-1", "--format=%s"]) == summary
        });
        // Back from the diff to the log, which shows the new commit.
        app.press("Escape");
        app.wait_until_shows(summary);
        app.pause(Duration::from_secs(1));
    }
}

/// Selects the commit `summary` and opens its `file_name`'s diff.
pub(super) fn open_diff(app: &mut impl Driver, summary: &str, file_name: &str) {
    app.click(summary);
    app.wait_until_shows(file_name);
    app.click(file_name);
    app.wait_until_shows(INLINE);
}
