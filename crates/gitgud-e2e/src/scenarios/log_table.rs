//! Port of `e2e/log-table.spec.ts`: the rows drawn, row selection by click, ctrl and shift, the keyboard, search,
//! and the context menu. Its column cases are unit tests of `log_table::columns`.

use std::path::Path;

use gitgud_git::test_repo::TestRepo;

use super::Scenario;
use super::search_merge::search;
use crate::driver::{DEFAULT_WAIT, Driver};

const COMMITS: usize = 60;

/// A linear history of empty commits, "commit 1" the oldest.
fn long_log() -> TestRepo {
    let repo = TestRepo::empty();
    for number in 1..=COMMITS {
        repo.commit_all_at(
            &format!("commit {number}"),
            &format!("{} +0000", 1_700_000_000 + number * 60),
        );
    }
    repo
}

fn commit(number: usize) -> String {
    format!("commit {number}")
}

/// How many commit rows are drawn now.
fn drawn_row_count(app: &mut impl Driver) -> usize {
    (1..=COMMITS)
        .filter(|&number| app.shows(&commit(number)))
        .count()
}

fn sorted(mut labels: Vec<String>) -> Vec<String> {
    labels.sort();
    labels
}

macro_rules! log_scenario {
    ($type:ident, $name:literal, |$app:ident| $body:block) => {
        pub struct $type(TestRepo);

        impl Scenario for $type {
            const NAME: &'static str = $name;

            fn create() -> Self {
                Self(long_log())
            }

            fn repo_path(&self) -> &Path {
                &self.0.path
            }

            fn run(&self, $app: &mut impl Driver) {
                $app.wait_until_shows(&commit(COMMITS));
                $body
            }
        }
    };
}

log_scenario!(LogSelection, "log-selection", |app| {
    app.click(&commit(57));
    assert_eq!(app.selected(), [commit(57)]);

    // Ctrl+click toggles a row.
    app.click_with("ctrl", &commit(55));
    assert_eq!(sorted(app.selected()), [commit(55), commit(57)]);
    app.click_with("ctrl", &commit(55));
    assert_eq!(app.selected(), [commit(57)]);

    // Shift+click selects a range from the row clicked last.
    app.click(&commit(57));
    app.click_with("shift", &commit(52));
    assert_eq!(
        sorted(app.selected()),
        (52..=57).map(commit).collect::<Vec<_>>()
    );

    // A plain click after a range selects that row only.
    app.click(&commit(50));
    assert_eq!(app.selected(), [commit(50)]);

    // A selection made far down the log.
    app.press("End");
    app.wait_until_shows(&commit(3));
    app.click(&commit(3));
    app.click_with("shift", &commit(1));
    assert_eq!(sorted(app.selected()), [commit(1), commit(2), commit(3)]);
});

log_scenario!(LogKeyboard, "log-keyboard", |app| {
    app.click(&commit(59));
    app.press("ArrowDown");
    assert_eq!(app.selected(), [commit(58)]);
    app.press("shift+ArrowDown");
    app.press("shift+ArrowDown");
    assert_eq!(sorted(app.selected()), [commit(56), commit(57), commit(58)]);
    app.press("ArrowUp");
    assert_eq!(app.selected(), [commit(57)]);
});

log_scenario!(LogJump, "log-jump", |app| {
    // Only the rows in the window are drawn.
    let drawn = drawn_row_count(app);
    assert!(drawn > 10 && drawn < COMMITS / 2, "{drawn} rows drawn");

    app.click(&commit(COMMITS));
    app.press("End");
    app.wait_for("the last commit", DEFAULT_WAIT, &mut |app| {
        app.selected().contains(&commit(1))
    });
    assert!(!app.shows(&commit(COMMITS)));
    app.beat();
    app.press("Home");
    app.wait_for("the first commit", DEFAULT_WAIT, &mut |app| {
        app.selected().contains(&commit(COMMITS))
    });
    assert!(!app.shows(&commit(1)));

    // Search scrolls to the commit it selects.
    search(app, "commit 12", &commit(12));
});

log_scenario!(LogSelectAll, "log-select-all", |app| {
    app.click(&commit(COMMITS));
    app.press("ctrl+a");
    // Only the rows in the window are drawn.
    assert!(app.selected().len() > 10);
});

log_scenario!(LogMenu, "log-menu", |app| {
    app.right_click(&commit(58));
    app.wait_until_shows("Copy commit sha");
    assert!(app.shows("Checkout this commit"));
});
