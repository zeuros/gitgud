use super::*;
use crate::history::git_action;
use gitgud_git::test_repo::TestRepo;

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
