//! The git commands the user ran through the app, newest first, and the action runner recording them.

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use gitgud_git::{Git, Result, undo};

/// Older records are dropped past this many.
pub const MAX_RECORDS: usize = 500;

#[derive(Clone, Debug, PartialEq)]
pub struct CommandRecord {
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub timestamp: SystemTime,
    pub success: bool,
}

/// Shared by the threads running git: recording takes `&self`.
#[derive(Debug, Default)]
pub struct CommandHistory {
    records: Mutex<VecDeque<CommandRecord>>,
}

impl CommandHistory {
    pub fn record<Arg: AsRef<str>>(&self, args: &[Arg], cwd: &Path, success: bool) {
        let mut records = self
            .records
            .lock()
            .unwrap_or_else(|poison| poison.into_inner());
        records.push_front(CommandRecord {
            args: args.iter().map(|arg| arg.as_ref().to_string()).collect(),
            cwd: cwd.to_path_buf(),
            timestamp: SystemTime::now(),
            success,
        });
        records.truncate(MAX_RECORDS);
    }

    /// Newest first.
    pub fn records(&self) -> Vec<CommandRecord> {
        self.records
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
            .iter()
            .cloned()
            .collect()
    }
}

/// Runs a git command of the user: recorded in `history`, and journaled in the reflog of HEAD when it wouldn't show
/// there otherwise (stashes, branches, tags), to be undoable.
pub fn git_action(git: &Git, history: &CommandHistory, args: &[&str]) -> Result<String> {
    git_action_with_env(git, history, args, &[])
}

/// [`git_action`] with variables added to git's environment, e.g. a credential from the sign-in dialog.
pub fn git_action_with_env(
    git: &Git,
    history: &CommandHistory,
    args: &[&str],
    env: &[(String, String)],
) -> Result<String> {
    undo::run_journaled(git, args, || {
        // The pool's shells keep their environment: only a call with its own spawns a process.
        let result = if env.is_empty() {
            git.run(args)
        } else {
            git.run_with_env(args, env)
        };
        history.record(args, git.cwd(), result.is_ok());
        result
    })
}

#[cfg(test)]
mod tests;
