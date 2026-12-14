//! What each toolbar button does and when it applies: pure functions of the repository and the facts loaded for it.

use std::time::Duration;

use egui::{Key, KeyboardShortcut, Modifiers};
use gitgud_core::repos::{Refresh, Repo};
use gitgud_git::operation::GitOperation;
use gitgud_git::remote::Remote;

use super::facts::Facts;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolbarAction {
    Push,
    Pull,
    Fetch,
    Stash,
    Pop,
    Undo,
    Redo,
    ContinueOperation,
    SkipOperation,
    AbortOperation,
    /// Conflicts left by applying a stash, which no operation is in progress for.
    AbortStashApply,
    Refresh,
}

/// The keyboard shortcuts, the ones with Shift first: egui matches a shortcut whatever extra Shift is held.
pub const SHORTCUTS: [(KeyboardShortcut, ToolbarAction); 9] = [
    (shift_command(Key::P), ToolbarAction::Pull),
    (shift_command(Key::F), ToolbarAction::Fetch),
    (shift_command(Key::S), ToolbarAction::Stash),
    (shift_command(Key::U), ToolbarAction::Pop),
    (shift_command(Key::Z), ToolbarAction::Redo),
    (command(Key::P), ToolbarAction::Push),
    (command(Key::Z), ToolbarAction::Undo),
    (command(Key::Y), ToolbarAction::Redo),
    (
        KeyboardShortcut::new(Modifiers::NONE, Key::F5),
        ToolbarAction::Refresh,
    ),
];

const fn command(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::COMMAND, key)
}

const fn shift_command(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), key)
}

/// The first shortcut of `action`, for its tooltip.
pub fn shortcut_of(action: ToolbarAction) -> Option<KeyboardShortcut> {
    SHORTCUTS
        .iter()
        .find(|(_, shortcut_action)| *shortcut_action == action)
        .map(|(shortcut, _)| *shortcut)
}

/// The buttons shown while `operation` is stopped in progress.
pub fn operation_actions(operation: GitOperation) -> Vec<ToolbarAction> {
    let mut actions = vec![ToolbarAction::ContinueOperation];
    if operation.can_skip() {
        actions.push(ToolbarAction::SkipOperation);
    }
    actions.push(ToolbarAction::AbortOperation);
    actions
}

/// Whether `action` applies; nothing does while another toolbar action runs, except a refresh.
pub fn is_enabled(
    action: ToolbarAction,
    repo: &Repo,
    facts: &Facts,
    running: Option<ToolbarAction>,
) -> bool {
    if action == ToolbarAction::Refresh {
        return true;
    }
    if running.is_some() {
        return false;
    }
    let data = repo.data();
    let operation = data.operation_in_progress;
    let has_changes = data.work_dir_status.has_changes();
    match action {
        ToolbarAction::Push => {
            operation.is_none()
                && repo
                    .head_branch()
                    .is_some_and(|branch| branch.push_target.is_some())
        }
        ToolbarAction::Pull => operation.is_none() && head_upstream_exists(repo),
        ToolbarAction::Fetch => !data.remotes.is_empty(),
        ToolbarAction::Stash => operation.is_none() && has_changes,
        ToolbarAction::Pop => operation.is_none() && !data.stashes.is_empty(),
        ToolbarAction::Undo => operation.is_none() && facts.undo.undo_label.is_some(),
        ToolbarAction::Redo => operation.is_none() && facts.undo.redo_label.is_some(),
        // With nothing left to commit, git refuses to continue and suggests skipping.
        ToolbarAction::ContinueOperation => operation.is_some_and(|operation| {
            data.work_dir_status.conflicted.is_empty() && (!operation.can_skip() || has_changes)
        }),
        ToolbarAction::SkipOperation => operation.is_some_and(GitOperation::can_skip),
        ToolbarAction::AbortOperation => operation.is_some(),
        ToolbarAction::AbortStashApply => {
            operation.is_none() && !data.work_dir_status.conflicted.is_empty()
        }
        ToolbarAction::Refresh => true,
    }
}

/// The git command `action` runs, and what it makes outdated; `None` for undo, redo and refresh, which aren't one command.
pub fn git_command(action: ToolbarAction, repo: &Repo) -> Option<(Vec<String>, Refresh)> {
    let strings = |args: &[&str]| args.iter().map(|arg| arg.to_string()).collect();
    let operation = || repo.data().operation_in_progress.map(operation_command);
    let command = match action {
        ToolbarAction::Push => {
            let branch = repo.head_branch()?;
            let (remote, remote_branch) =
                split_upstream(branch.push_target.as_deref()?, &repo.data().remotes)?;
            let refspec = format!("{}:{remote_branch}", branch.name);
            let args: &[&str] = if branch.upstream.is_none() {
                &["push", "--set-upstream", remote, &refspec]
            } else {
                &["push", remote, &refspec]
            };
            (strings(args), Refresh::LogsAndBranches)
        }
        ToolbarAction::Pull => (strings(&["pull"]), Refresh::All),
        // --prune also forgets the branches deleted on the remote.
        ToolbarAction::Fetch => (strings(&["fetch", "--prune"]), Refresh::LogsAndBranches),
        ToolbarAction::Stash => (strings(&["stash", "push", "-u"]), Refresh::All),
        ToolbarAction::Pop => (strings(&["stash", "pop"]), Refresh::All),
        ToolbarAction::ContinueOperation => (strings(&[operation()?, "--continue"]), Refresh::All),
        ToolbarAction::SkipOperation => (strings(&[operation()?, "--skip"]), Refresh::All),
        ToolbarAction::AbortOperation => (strings(&[operation()?, "--abort"]), Refresh::All),
        ToolbarAction::Undo
        | ToolbarAction::Redo
        | ToolbarAction::Refresh
        | ToolbarAction::AbortStashApply => return None,
    };
    Some(command)
}

/// The button a git command started elsewhere, e.g. a force push from a dialog, animates.
pub fn action_of_command(args: &[String]) -> Option<ToolbarAction> {
    let words: Vec<&str> = args.iter().map(String::as_str).take(2).collect();
    match words.as_slice() {
        ["push", ..] => Some(ToolbarAction::Push),
        ["pull", ..] => Some(ToolbarAction::Pull),
        ["fetch", ..] => Some(ToolbarAction::Fetch),
        ["stash", "push"] => Some(ToolbarAction::Stash),
        ["stash", "pop"] => Some(ToolbarAction::Pop),
        _ => None,
    }
}

/// The action still running at the start of a frame: a git command until the app has nothing left to run or
/// load, undo and redo until their thread answers.
pub fn still_running(
    running: Option<ToolbarAction>,
    is_refreshing: bool,
    undo_answered: bool,
) -> Option<ToolbarAction> {
    match running? {
        ToolbarAction::Undo | ToolbarAction::Redo if undo_answered => None,
        ToolbarAction::Undo | ToolbarAction::Redo => running,
        _ if is_refreshing => running,
        _ => None,
    }
}

/// The steps restoring the conflicted files to HEAD; those not in HEAD are removed. The stash itself is kept.
pub fn abort_stash_apply_steps(
    conflicted_paths: &[String],
    paths_in_head: &[String],
) -> Vec<Vec<String>> {
    fn with_paths(command: &[&str], paths: &[&String]) -> Vec<String> {
        let command = command.iter().map(|word| word.to_string());
        let separator = std::iter::once("--".to_string());
        command
            .chain(separator)
            .chain(paths.iter().map(|path| path.to_string()))
            .collect()
    }
    let (kept, added): (Vec<&String>, Vec<&String>) = conflicted_paths
        .iter()
        .partition(|path| paths_in_head.contains(path));
    let all: Vec<&String> = conflicted_paths.iter().collect();
    let mut steps = vec![with_paths(&["reset", "-q"], &all)];
    if !kept.is_empty() {
        steps.push(with_paths(&["checkout", "HEAD"], &kept));
    }
    if !added.is_empty() {
        steps.push(with_paths(&["clean", "-fq"], &added));
    }
    steps
}

/// `git <command> --continue` and the like.
pub fn operation_command(operation: GitOperation) -> &'static str {
    match operation {
        GitOperation::Rebase => "rebase",
        GitOperation::CherryPick => "cherry-pick",
        GitOperation::Revert => "revert",
        GitOperation::Merge => "merge",
    }
}

/// `origin/feature/x` as remote and branch, the longest known remote name winning: a remote's name may hold `/`.
pub fn split_upstream<'a>(upstream: &'a str, remotes: &[Remote]) -> Option<(&'a str, &'a str)> {
    let known_remote = remotes
        .iter()
        .filter(|remote| {
            upstream
                .strip_prefix(remote.name.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
        })
        .map(|remote| remote.name.len())
        .max();
    match known_remote {
        Some(length) => Some((&upstream[..length], &upstream[length + 1..])),
        None => upstream.split_once('/'),
    }
}

/// "12s ago", "3m ago", "5h ago", "2d ago".
pub fn ago(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs();
    match seconds {
        0..60 => format!("{seconds}s ago"),
        60..3600 => format!("{}m ago", seconds / 60),
        3600..86400 => format!("{}h ago", seconds / 3600),
        _ => format!("{}d ago", seconds / 86400),
    }
}

/// The checked out branch has an upstream that still exists: a gone upstream can't be pulled.
fn head_upstream_exists(repo: &Repo) -> bool {
    let Some(upstream) = repo
        .head_branch()
        .and_then(|branch| branch.upstream.as_deref())
    else {
        return false;
    };
    repo.data()
        .branches
        .iter()
        .any(|branch| branch.is_remote() && branch.name == upstream)
}

#[cfg(test)]
mod tests;
