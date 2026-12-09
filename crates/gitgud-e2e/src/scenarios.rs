//! The scenarios, written once against `Driver`: the tests run them headless, `cargo xtask video` live.

use std::path::Path;

use crate::driver::Driver;

mod demo;
mod diff_staging;
mod git_ops;
mod interactive_rebase;
mod left_panel_keyboard;
mod log_table;
mod push;
mod rebase_conflict;
mod search_merge;
mod stash_menu;
mod worktrees;

/// A repository to open and what to do with it.
pub trait Scenario: Sized {
    /// The name `cargo xtask video` runs it by.
    const NAME: &'static str;
    /// Builds the repositories, in temp dirs that live as long as the scenario.
    fn create() -> Self;
    /// The repository the app opens.
    fn repo_path(&self) -> &Path;
    fn run(&self, app: &mut impl Driver);
}

/// Runs `$callback::<Scenario>(args)` for the scenario called `$name`; false when there is none.
#[macro_export]
macro_rules! with_scenario {
    ($name:expr, $callback:ident($($argument:expr),*)) => {{
        use $crate::scenarios::{Scenario as _, *};
        match $name {
            GitOps::NAME => {
                $callback::<GitOps>($($argument),*);
                true
            }
            DiffStaging::NAME => {
                $callback::<DiffStaging>($($argument),*);
                true
            }
            Push::NAME => {
                $callback::<Push>($($argument),*);
                true
            }
            RebaseConflictResolve::NAME => {
                $callback::<RebaseConflictResolve>($($argument),*);
                true
            }
            RebaseConflictAbort::NAME => {
                $callback::<RebaseConflictAbort>($($argument),*);
                true
            }
            LogSelection::NAME => {
                $callback::<LogSelection>($($argument),*);
                true
            }
            LogKeyboard::NAME => {
                $callback::<LogKeyboard>($($argument),*);
                true
            }
            LogJump::NAME => {
                $callback::<LogJump>($($argument),*);
                true
            }
            LogSelectAll::NAME => {
                $callback::<LogSelectAll>($($argument),*);
                true
            }
            LogMenu::NAME => {
                $callback::<LogMenu>($($argument),*);
                true
            }
            StashMenu::NAME => {
                $callback::<StashMenu>($($argument),*);
                true
            }
            LeftPanelKeyboard::NAME => {
                $callback::<LeftPanelKeyboard>($($argument),*);
                true
            }
            LogSearch::NAME => {
                $callback::<LogSearch>($($argument),*);
                true
            }
            MergeEditor::NAME => {
                $callback::<MergeEditor>($($argument),*);
                true
            }
            Reword::NAME => {
                $callback::<Reword>($($argument),*);
                true
            }
            DropCommit::NAME => {
                $callback::<DropCommit>($($argument),*);
                true
            }
            SquashCommit::NAME => {
                $callback::<SquashCommit>($($argument),*);
                true
            }
            InteractiveRebaseDrop::NAME => {
                $callback::<InteractiveRebaseDrop>($($argument),*);
                true
            }
            DropCommitConflict::NAME => {
                $callback::<DropCommitConflict>($($argument),*);
                true
            }
            InteractiveRebaseConflictAbort::NAME => {
                $callback::<InteractiveRebaseConflictAbort>($($argument),*);
                true
            }
            Worktrees::NAME => {
                $callback::<Worktrees>($($argument),*);
                true
            }
            Demo::NAME => {
                $callback::<Demo>($($argument),*);
                true
            }
            _ => false,
        }
    }};
}

/// Every scenario's name.
pub const NAMES: [&str; 22] = [
    GitOps::NAME,
    DiffStaging::NAME,
    Push::NAME,
    RebaseConflictResolve::NAME,
    RebaseConflictAbort::NAME,
    LogSelection::NAME,
    LogKeyboard::NAME,
    LogJump::NAME,
    LogSelectAll::NAME,
    LogMenu::NAME,
    StashMenu::NAME,
    LeftPanelKeyboard::NAME,
    LogSearch::NAME,
    MergeEditor::NAME,
    Reword::NAME,
    DropCommit::NAME,
    SquashCommit::NAME,
    InteractiveRebaseDrop::NAME,
    DropCommitConflict::NAME,
    InteractiveRebaseConflictAbort::NAME,
    Worktrees::NAME,
    Demo::NAME,
];

pub use demo::Demo;
pub use diff_staging::DiffStaging;
pub use git_ops::GitOps;
pub use interactive_rebase::{
    DropCommit, DropCommitConflict, InteractiveRebaseConflictAbort, InteractiveRebaseDrop, Reword,
    SquashCommit,
};
pub use left_panel_keyboard::LeftPanelKeyboard;
pub use log_table::{LogJump, LogKeyboard, LogMenu, LogSelectAll, LogSelection};
pub use push::Push;
pub use rebase_conflict::{RebaseConflictAbort, RebaseConflictResolve};
pub use search_merge::{LogSearch, MergeEditor};
pub use stash_menu::StashMenu;
pub use worktrees::Worktrees;
