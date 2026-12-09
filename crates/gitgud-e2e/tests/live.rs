//! The scenarios on a real window under Xvfb (`cargo build -p gitgud` first): ignored by default, as they need the
//! display, accessibility and input tools installed. Run with `cargo test -p gitgud-e2e --test live -- --ignored`.

use gitgud_e2e::live::{Live, app_binary};
use gitgud_e2e::scenarios::Scenario;

fn run_live<S: Scenario>() {
    let scenario = S::create();
    let mut app = Live::launch(&app_binary(), &scenario, 1.0);
    scenario.run(&mut app);
}

macro_rules! live_tests {
    ($($test:ident: $($scenario:ident)::+),* $(,)?) => {
        $(
            #[test]
            #[ignore = "needs Xvfb, AT-SPI and xdotool"]
            fn $test() {
                run_live::<gitgud_e2e::scenarios::$($scenario)::+>();
            }
        )*
    };
}

live_tests! {
    git_ops: GitOps,
    diff_staging: DiffStaging,
    push: Push,
    rebase_conflict_resolve: RebaseConflictResolve,
    rebase_conflict_abort: RebaseConflictAbort,
    log_selection: LogSelection,
    log_keyboard: LogKeyboard,
    log_jump: LogJump,
    log_select_all: LogSelectAll,
    log_menu: LogMenu,
    stash_menu: StashMenu,
    left_panel_keyboard: LeftPanelKeyboard,
    log_search: LogSearch,
    merge_editor: MergeEditor,
    reword: Reword,
    drop_commit: DropCommit,
    squash_commit: SquashCommit,
    interactive_rebase_drop: InteractiveRebaseDrop,
    drop_commit_conflict: DropCommitConflict,
    interactive_rebase_conflict_abort: InteractiveRebaseConflictAbort,
    worktrees: Worktrees,
    demo: Demo,
}
