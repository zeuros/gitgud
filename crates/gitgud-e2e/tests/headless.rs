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
    move_commit_down: MoveCommitDown,
    fixup_commit: FixupCommit,
    fixup_conflict_abort: FixupConflictAbort,
    menu_shortcuts: MenuShortcuts,
    worktrees: Worktrees,
    demo: Demo,
    website_log: WebsiteLog,
    website_diff: WebsiteDiff,
    website_changes: WebsiteChanges,
    quest_01_first_commit: quests::FirstCommit,
    quest_02_branch: quests::Branch,
    quest_03_stash: quests::Stash,
    quest_04_fast_forward: quests::FastForward,
    quest_05_merge: quests::Merge,
    quest_06_merge_conflict: quests::MergeConflict,
    quest_07_rebase: quests::Rebase,
    quest_08_cherry_pick: quests::CherryPick,
    quest_09_remote: quests::Remote,
    quest_10_reword: quests::Reword,
    quest_11_fixup: quests::Fixup,
    quest_12_squash: quests::Squash,
    quest_13_reorder_conflict: quests::ReorderConflict,
    quest_14_undo: quests::Undo,
}

#[test]
#[ignore = "needs the fake Claude on the app's PATH: run it live"]
fn quest_15_worktree_agent() {
    run_headless::<gitgud_e2e::scenarios::quests::WorktreeAgent>();
}

#[test]
#[ignore = "needs the fake Claude on the app's PATH: run it live"]
fn quest_16_lord_reflog() {
    run_headless::<gitgud_e2e::scenarios::quests::LordReflog>();
}
