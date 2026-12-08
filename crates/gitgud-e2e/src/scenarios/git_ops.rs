//! Port of `e2e/git-ops.spec.ts`: the commit graph, branch navigation, stash and pop.

use std::path::Path;

use super::Scenario;
use crate::demo_repo::DemoRepos;
use crate::driver::{DEFAULT_WAIT, Driver};

const STASH: &str = "\u{f187}  Stash";
const POP: &str = "\u{f01c}  Pop";

pub struct GitOps(DemoRepos);

impl Scenario for GitOps {
    const NAME: &'static str = "git-ops";

    fn create() -> Self {
        Self(DemoRepos::create())
    }

    fn repo_path(&self) -> &Path {
        &self.0.base
    }

    fn run(&self, app: &mut impl Driver) {
        // The commit graph loads, with the working tree's changes on top.
        app.wait_until_shows("feat: initialize project");
        app.wait_until_shows("docs: update README");
        assert_eq!(app.count("WIP"), 1);

        // Branch navigation.
        app.double_click("feature/dark-mode");
        app.wait_for("the checkout", DEFAULT_WAIT, &mut |app| {
            app.shows("feat: theme toggle with localStorage persistence")
        });
        app.beat();
        app.double_click("main");
        app.wait_until_shows("docs: update README");

        // Stash takes the WIP row away, pop brings it back.
        app.click(STASH);
        app.wait_for("the stash", DEFAULT_WAIT, &mut |app| app.count("WIP") == 0);
        app.beat();
        app.click(POP);
        app.wait_for("the pop", DEFAULT_WAIT, &mut |app| app.count("WIP") == 1);
    }
}
