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
mod tests {
    use super::*;
    use crate::history::git_action;
    use crate::test_repo::TestRepo;

    #[test]
    fn undoes_then_redoes_a_commit() {
        let repo = TestRepo::new();
        let first = repo.head();
        let second = repo.commit("b", "b", "add b");
        let git = repo.git();
        let history = CommandHistory::default();

        assert_eq!(
            undo_state(&git).undo_label.as_deref(),
            Some("Undo commit: add b")
        );
        assert_eq!(undo(&git, &history).unwrap(), "Undo commit: add b");
        assert_eq!(repo.head(), first);
        // Its changes come back staged.
        assert_eq!(repo.run(&["diff", "--cached", "--name-only"]), "b");
        assert_eq!(history.records()[0].args[..2], ["reset", "--soft"]);

        assert_eq!(
            undo_state(&git).redo_label.as_deref(),
            Some("Redo commit: add b")
        );
        redo(&git, &history).unwrap();
        assert_eq!(repo.head(), second);
        assert_eq!(undo_state(&git).redo_label, None);
    }

    #[test]
    fn undoes_a_journaled_branch_creation() {
        let repo = TestRepo::new();
        let git = repo.git();
        let history = CommandHistory::default();
        git_action(&git, &history, &["branch", "feature"]).unwrap();

        assert_eq!(
            undo(&git, &history).unwrap(),
            "Undo creation of branch feature"
        );
        assert_eq!(repo.run(&["branch", "--list", "feature"]), "");
    }

    #[test]
    fn tells_when_there_is_nothing_to_redo() {
        let repo = TestRepo::new();
        let git = repo.git();
        let error = redo(&git, &CommandHistory::default()).unwrap_err();
        assert_eq!(error.to_string(), "Nothing to redo");
        assert!(CommandHistory::default().records().is_empty());
    }

    #[test]
    fn a_repository_without_commits_has_nothing_to_undo() {
        let repo = TestRepo::new();
        let empty = repo.root.path().join("empty");
        std::fs::create_dir(&empty).unwrap();
        let git = Git::new(&empty);
        git.run(&["init", "-q"]).unwrap();
        assert_eq!(undo_state(&git), UndoState::default());
    }
}
