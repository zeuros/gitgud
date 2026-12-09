//! The scenarios, written once against `Driver`: the tests run them headless, `cargo xtask video` live.

use std::path::Path;

use crate::driver::Driver;

mod demo;
mod diff_staging;
mod git_ops;
mod interactive_rebase;
mod left_panel_keyboard;
mod log_table;
mod menu_shortcuts;
mod push;
pub mod quests;
mod rebase_conflict;
mod search_merge;
mod stash_menu;
mod website;
mod worktrees;

/// A repository to open and what to do with it.
pub trait Scenario: Sized {
    /// The name `cargo xtask video` runs it by.
    const NAME: &'static str;
    /// Builds the repositories, in temp dirs that live as long as the scenario.
    fn create() -> Self;
    /// The repository the app opens.
    fn repo_path(&self) -> &Path;
    /// The Claude config dir the fake Claude plays its tasks from, for scenarios with agents.
    fn claude_config_dir(&self) -> Option<&Path> {
        None
    }
    fn run(&self, app: &mut impl Driver);
}

/// What runs a scenario picked by name: `run_named` calls `run::<TheScenario>()`.
pub trait ScenarioRunner {
    fn run<S: Scenario>(&mut self);
}

macro_rules! registry {
    (scenarios: [$($scenario:ty,)*], quests: [$($quest:ty,)*], website: [$($shot:ty,)*] $(,)?) => {
        /// Every scenario's name, quests aside.
        pub const NAMES: &[&str] = &[$(<$scenario>::NAME),*];
        /// The quests' names: the videos of the website's quests.
        pub const QUEST_NAMES: &[&str] = &[$(<$quest>::NAME),*];
        /// The website's screenshots' names.
        pub const WEBSITE_NAMES: &[&str] = &[$(<$shot>::NAME),*];

        /// Runs the scenario, quest or screenshot called `name` with `runner`; false when there is none.
        pub fn run_named(name: &str, runner: &mut impl ScenarioRunner) -> bool {
            $(if name == <$scenario>::NAME {
                runner.run::<$scenario>();
                return true;
            })*
            $(if name == <$quest>::NAME {
                runner.run::<$quest>();
                return true;
            })*
            $(if name == <$shot>::NAME {
                runner.run::<$shot>();
                return true;
            })*
            false
        }
    };
}

registry! {
    scenarios: [
        GitOps,
        DiffStaging,
        Push,
        RebaseConflictResolve,
        RebaseConflictAbort,
        LogSelection,
        LogKeyboard,
        LogJump,
        LogSelectAll,
        LogMenu,
        StashMenu,
        LeftPanelKeyboard,
        LogSearch,
        MergeEditor,
        Reword,
        DropCommit,
        SquashCommit,
        InteractiveRebaseDrop,
        DropCommitConflict,
        InteractiveRebaseConflictAbort,
        MoveCommitDown,
        FixupCommit,
        FixupConflictAbort,
        MenuShortcuts,
        Worktrees,
        Demo,
    ],
    quests: [
        quests::FirstCommit,
        quests::Branch,
        quests::Stash,
        quests::FastForward,
        quests::Merge,
        quests::MergeConflict,
        quests::Rebase,
        quests::CherryPick,
        quests::Remote,
        quests::Reword,
        quests::Fixup,
        quests::Squash,
        quests::ReorderConflict,
        quests::Undo,
        quests::WorktreeAgent,
        quests::LordReflog,
    ],
    website: [
        WebsiteLog,
        WebsiteDiff,
        WebsiteChanges,
    ],
}

pub use demo::Demo;
pub use diff_staging::DiffStaging;
pub use git_ops::GitOps;
pub use interactive_rebase::{
    DropCommit, DropCommitConflict, FixupCommit, FixupConflictAbort,
    InteractiveRebaseConflictAbort, InteractiveRebaseDrop, MoveCommitDown, Reword, SquashCommit,
};
pub use left_panel_keyboard::LeftPanelKeyboard;
pub use log_table::{LogJump, LogKeyboard, LogMenu, LogSelectAll, LogSelection};
pub use menu_shortcuts::MenuShortcuts;
pub use push::Push;
pub use rebase_conflict::{RebaseConflictAbort, RebaseConflictResolve};
pub use search_merge::{LogSearch, MergeEditor};
pub use stash_menu::StashMenu;
pub use website::{WebsiteChanges, WebsiteDiff, WebsiteLog};
pub use worktrees::Worktrees;
