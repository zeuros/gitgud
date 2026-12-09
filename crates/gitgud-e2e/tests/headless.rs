//! Every scenario, run headless on `egui_kittest`.

use gitgud_e2e::headless::Headless;
use gitgud_e2e::scenarios::Scenario;

fn run_headless<S: Scenario>() {
    let scenario = S::create();
    let mut app = Headless::open(scenario.repo_path());
    scenario.run(&mut app);
}

macro_rules! headless_tests {
    ($($test:ident: $($scenario:ident)::+),* $(,)?) => {
        $(
            #[test]
            fn $test() {
                run_headless::<gitgud_e2e::scenarios::$($scenario)::+>();
            }
        )*
    };
}

headless_tests! {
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
