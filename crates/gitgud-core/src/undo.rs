//! Undo and redo of the user's actions, planned from a fresh read of the reflog of HEAD (see `gitgud_git::undo`).

use std::io;

use gitgud_git::undo::{self, ReflogEntry, UndoPlan};
use gitgud_git::{Git, Result};

use crate::history::CommandHistory;

/// What undo and redo would do, for their buttons' tooltips; `None` when there is nothing to undo / redo.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UndoState {
    pub undo_label: Option<String>,
    pub redo_label: Option<String>,
}

/// Read again whenever the log, stashes, branches or tags change: whatever can be undone shows up in one of these.
pub fn undo_state(git: &Git) -> UndoState {
    let reflog = reflog_or_empty(git);
    UndoState {
        undo_label: undo::plan_undo(&reflog).map(|plan| plan.label),
        redo_label: undo::plan_redo(&reflog).map(|plan| plan.label),
    }
}

/// Undoes the newest action not already undone; returns what was undone ("Undo commit: …").
pub fn undo(git: &Git, history: &CommandHistory) -> Result<String> {
    apply(
        git,
        history,
        undo::plan_undo(&reflog_or_empty(git)),
        "Nothing to undo",
    )
}

/// Redoes the newest undo, as long as nothing else happened since; returns what was redone.
pub fn redo(git: &Git, history: &CommandHistory) -> Result<String> {
    apply(
        git,
        history,
        undo::plan_redo(&reflog_or_empty(git)),
        "Nothing to redo",
    )
}

// A repository without commits has no reflog yet.
fn reflog_or_empty(git: &Git) -> Vec<ReflogEntry> {
    undo::reflog(git).unwrap_or_default()
}

fn apply(
    git: &Git,
    history: &CommandHistory,
    plan: Option<UndoPlan>,
    nothing_message: &str,
) -> Result<String> {
    let Some(plan) = plan else {
        return Err(io::Error::other(nothing_message).into());
    };

    let result = undo::run_plan(git, &plan);
    for step in &plan.steps {
        history.record(&step.args, git.cwd(), result.is_ok());
    }
    result.map(|()| plan.label)
}

#[cfg(test)]
mod tests;
