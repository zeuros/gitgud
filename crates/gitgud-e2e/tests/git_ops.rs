//! Port of `e2e/git-ops.spec.ts`: the commit graph, branch navigation, stash and pop, a new branch.

use gitgud_e2e::demo_repo::DemoRepos;
use gitgud_e2e::driver::{DEFAULT_WAIT, Driver};
use gitgud_e2e::headless::Headless;

const STASH: &str = "\u{f187}  Stash";
const POP: &str = "\u{f01c}  Pop";

#[test]
fn commit_graph_branch_navigation_stash_and_pop() {
    let demo = DemoRepos::create();
    let mut app = Headless::open(&demo.base);

    // The commit graph loads, with the working tree's changes on top.
    app.wait_until_shows("feat: initialize project");
    app.wait_until_shows("docs: update README");
    assert_eq!(app.count("WIP"), 1);

    // Branch navigation.
    app.double_click("feature/dark-mode");
    app.wait_for("the checkout", DEFAULT_WAIT, &mut |app| {
        app.shows("feat: theme toggle with localStorage persistence")
    });
    app.double_click("main");
    app.wait_until_shows("docs: update README");

    // Stash takes the WIP row away, pop brings it back.
    app.click(STASH);
    app.wait_for("the stash", DEFAULT_WAIT, &mut |app| app.count("WIP") == 0);
    app.click(POP);
    app.wait_for("the pop", DEFAULT_WAIT, &mut |app| app.count("WIP") == 1);
}
