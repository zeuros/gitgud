//! Port of `e2e/diff-staging.spec.ts`: a committed diff, the view modes, staging and committing.

use gitgud_e2e::demo_repo::DemoRepos;
use gitgud_e2e::driver::{DEFAULT_WAIT, Driver};
use gitgud_e2e::headless::Headless;

#[test]
fn committed_diff_view_modes_staging_and_commit() {
    let demo = DemoRepos::create();
    let mut app = Headless::open(&demo.base);
    app.wait_until_shows("feat: add base styles");

    // A committed diff, in each view mode.
    app.click("feat: add base styles");
    app.wait_until_shows("styles.css");
    app.click("styles.css");
    app.wait_until_shows("Modified");
    for mode in ["Inline", "Hunk", "Split"] {
        app.click(mode);
    }
    app.press("Escape");

    // The working tree's file: its diff, then everything staged.
    app.click("WIP");
    app.wait_until_shows("Stage all");
    app.click("app.js");
    app.wait_until_shows("Modified");
    app.click("Stage all");
    app.wait_for("both files staged", DEFAULT_WAIT, &mut |app| {
        app.shows("Unstage all") && !app.shows("Stage all")
    });
    assert_eq!(
        demo.git(&["diff", "--cached", "--name-only"]),
        "app.js\nstyles.css"
    );

    // Commit, then close the diff to see the log.
    app.type_into("Summary", "feat: add filter bar (WIP)");
    app.type_into(
        "Description",
        "Partial implementation — filter view toggle.",
    );
    app.click("Commit staged changes");
    app.press("Escape");
    app.wait_until_shows("feat: add filter bar (WIP)");
    assert_eq!(
        demo.git(&["log", "-1", "--format=%s%n%b"]),
        "feat: add filter bar (WIP)\nPartial implementation — filter view toggle."
    );
}
