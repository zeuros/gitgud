//! The website's and the metainfo's screenshots, taken by `cargo xtask website`: the history, a diff and the
//! working tree's changes of the demo repository.

use std::path::Path;

use super::Scenario;
use super::demo::{INLINE, open_diff};
use crate::demo_repo::DemoRepos;
use crate::driver::Driver;

const NEWEST_COMMIT: &str = "✨ feat: dark mode CSS with custom properties";

/// The branch graph with a commit selected.
pub struct WebsiteLog(DemoRepos);

impl Scenario for WebsiteLog {
    const NAME: &'static str = "website-log";

    fn create() -> Self {
        Self(DemoRepos::create())
    }

    fn repo_path(&self) -> &Path {
        &self.0.base
    }

    fn run(&self, app: &mut impl Driver) {
        app.wait_until_shows(NEWEST_COMMIT);
        app.click("✨ feat: theme toggle with localStorage persistence");
        app.wait_until_shows("app.js");
    }
}

/// A commit's diff.
pub struct WebsiteDiff(DemoRepos);

impl Scenario for WebsiteDiff {
    const NAME: &'static str = "website-diff";

    fn create() -> Self {
        Self(DemoRepos::create())
    }

    fn repo_path(&self) -> &Path {
        &self.0.base
    }

    fn run(&self, app: &mut impl Driver) {
        app.wait_until_shows(NEWEST_COMMIT);
        open_diff(app, NEWEST_COMMIT, "styles.css");
    }
}

/// The working tree's changes, a file's diff open.
pub struct WebsiteChanges(DemoRepos);

impl Scenario for WebsiteChanges {
    const NAME: &'static str = "website-changes";

    fn create() -> Self {
        Self(DemoRepos::create())
    }

    fn repo_path(&self) -> &Path {
        &self.0.base
    }

    fn run(&self, app: &mut impl Driver) {
        app.wait_until_shows(NEWEST_COMMIT);
        app.click("WIP");
        app.wait_until_shows("Unstaged files (2)");
        app.click("app.js");
        app.wait_until_shows(INLINE);
    }
}
