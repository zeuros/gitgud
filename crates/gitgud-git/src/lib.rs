//! Runs git through the shell pool and parses its output into models.

mod error;
mod git;

pub use error::{Error, Result};
pub use git::Git;

// Runner: shell pool, credentials, sequence editor, git dirs.
pub mod credential;
pub mod error_message;
pub mod git_path;
pub mod sequence_editor;
pub mod shell_pool;

// Log: commits, file history, commit files.
pub mod commit;
pub mod commit_files;
pub mod diff;
pub mod file_history;
pub mod log;

// Refs: branches, tags, remotes, stashes, worktrees.
pub mod branch;
pub mod permalink;
pub mod remote;
pub mod stash;
pub mod tag;
pub mod worktree;

// Working tree and operations.
pub mod conflict;
pub mod interactive_rebase;
pub mod operation;
pub mod patch;
pub mod rebase;
pub mod status;
#[cfg(any(test, feature = "test-support"))]
pub mod test_repo;
pub mod undo;
