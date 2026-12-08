//! Port of `e2e/log-table.spec.ts`: row selection by click, ctrl and shift, the keyboard, and the context menu.

use gitgud_e2e::driver::{DEFAULT_WAIT, Driver};
use gitgud_e2e::headless::Headless;
use gitgud_git::test_repo::TestRepo;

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

fn sorted(mut labels: Vec<String>) -> Vec<String> {
    labels.sort();
    labels
}

#[test]
fn selects_rows_with_click_ctrl_and_shift() {
    let repo = long_log();
    let mut app = Headless::open(&repo.path);
    app.wait_until_shows(&commit(COMMITS));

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
}

#[test]
fn moves_the_selection_with_the_arrow_keys_extending_it_with_shift() {
    let repo = long_log();
    let mut app = Headless::open(&repo.path);
    app.wait_until_shows(&commit(COMMITS));

    app.click(&commit(59));
    app.press("ArrowDown");
    assert_eq!(app.selected(), [commit(58)]);
    app.press("shift+ArrowDown");
    app.press("shift+ArrowDown");
    assert_eq!(sorted(app.selected()), [commit(56), commit(57), commit(58)]);
    app.press("ArrowUp");
    assert_eq!(app.selected(), [commit(57)]);
}

#[test]
fn jumps_to_the_last_commit_with_end_and_back_with_home() {
    let repo = long_log();
    let mut app = Headless::open(&repo.path);
    app.wait_until_shows(&commit(COMMITS));

    app.click(&commit(COMMITS));
    app.press("End");
    app.wait_for("the last commit", DEFAULT_WAIT, &mut |app| {
        app.selected().contains(&commit(1))
    });
    app.press("Home");
    app.wait_for("the first commit", DEFAULT_WAIT, &mut |app| {
        app.selected().contains(&commit(COMMITS))
    });
}

#[test]
fn selects_every_commit_with_ctrl_a() {
    let repo = long_log();
    let mut app = Headless::open(&repo.path);
    app.wait_until_shows(&commit(COMMITS));

    app.click(&commit(COMMITS));
    app.press("ctrl+a");
    // Only the rows in the window are drawn.
    assert!(app.selected().len() > 20);
}

#[test]
fn right_click_opens_the_commit_menu() {
    let repo = long_log();
    let mut app = Headless::open(&repo.path);
    app.wait_until_shows(&commit(COMMITS));

    app.right_click(&commit(58));
    app.wait_until_shows("Copy commit sha");
    assert!(app.shows("Checkout this commit"));
}
