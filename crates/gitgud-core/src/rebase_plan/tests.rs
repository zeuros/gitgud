use gitgud_git::interactive_rebase::{RebaseAction, rebase_entries};

use super::*;
use gitgud_git::test_repo::TestRepo;

fn subjects(repo: &TestRepo) -> String {
    repo.run(&["log", "--format=%s"])
}

#[test]
fn rewords_a_past_commit_keeping_local_changes() {
    let repo = TestRepo::new();
    let b = repo.commit("b", "b", "add b");
    repo.commit("c", "c", "add c");
    repo.write("a", "edited");
    repo.write("untracked", "new");
    let editor = repo.sequence_editor();

    reword(&repo.git(), &editor, &b, "Add b\n\nWith a body").unwrap();

    assert_eq!(subjects(&repo), "add c\nAdd b\nadd a");
    assert_eq!(
        repo.run(&["log", "-1", "--format=%b", "HEAD~1"]),
        "With a body"
    );
    assert_eq!(repo.run(&["status", "--porcelain"]), " M a\n?? untracked");
    assert_eq!(repo.run(&["stash", "list"]), "");
}

#[test]
fn rewords_the_root_commit() {
    let repo = TestRepo::new();
    let root = repo.head();
    repo.commit("b", "b", "add b");
    let editor = repo.sequence_editor();

    reword(&repo.git(), &editor, &root, "First").unwrap();

    assert_eq!(subjects(&repo), "add b\nFirst");
}

#[test]
fn squashes_a_chain_with_its_message() {
    let repo = TestRepo::new();
    let b = repo.commit("b", "b", "add b");
    let c = repo.commit("c", "c", "add c");
    repo.commit("d", "d", "add d");
    let editor = repo.sequence_editor();

    squash(&repo.git(), &editor, &[c, b], "b and c").unwrap();

    assert_eq!(subjects(&repo), "add d\nb and c\nadd a");
    assert_eq!(repo.run(&["ls-files"]), "a\nb\nc\nd");
}

#[test]
fn squashes_staged_changes_into_a_past_commit() {
    let repo = TestRepo::new();
    let b = repo.commit("b", "b", "add b");
    repo.commit("c", "c", "add c");
    repo.write("b", "fixed");
    repo.run(&["add", "b"]);
    repo.write("c", "unstaged");
    let editor = repo.sequence_editor();
    let history = CommandHistory::default();

    fixup(&repo.git(), &history, &editor, &b).unwrap();

    assert_eq!(subjects(&repo), "add c\nadd b\nadd a");
    assert_eq!(repo.run(&["show", "HEAD~1:b"]), "fixed");
    assert_eq!(repo.run(&["status", "--porcelain"]), " M c");
    assert_eq!(history.records()[0].args, ["commit", "--fixup", &b]);
}

#[test]
fn swaps_a_commit_with_its_parent() {
    let repo = TestRepo::new();
    let b = repo.commit("b", "b", "add b");
    let c = repo.commit("c", "c", "add c");
    repo.commit("d", "d", "add d");
    let editor = repo.sequence_editor();

    swap_commits(&repo.git(), &editor, &c, &b).unwrap();

    assert_eq!(subjects(&repo), "add d\nadd b\nadd c\nadd a");
}

#[test]
fn swaps_a_commit_with_the_root_commit() {
    let repo = TestRepo::new();
    let root = repo.head();
    let b = repo.commit("b", "b", "add b");
    let editor = repo.sequence_editor();

    swap_commits(&repo.git(), &editor, &b, &root).unwrap();

    assert_eq!(subjects(&repo), "add a\nadd b");
}

#[test]
fn rebases_as_the_entries_say() {
    let repo = TestRepo::new();
    let base = repo.head();
    repo.commit("b", "b", "add b");
    repo.commit("c", "c", "add c");
    repo.commit("d", "d", "add d");
    let git = repo.git();
    let editor = repo.sequence_editor();
    let (mut entries, merges_count) = rebase_entries(&git, Some(&base)).unwrap();
    assert_eq!(merges_count, 0);

    // Newest first: d, c, b.
    entries[0].action = RebaseAction::Reword;
    entries[0].message = "Add d".into();
    entries[1].action = RebaseAction::Drop;
    interactive_rebase(&git, &editor, Some(&base), &entries).unwrap();

    assert_eq!(subjects(&repo), "Add d\nadd b\nadd a");
    assert_eq!(repo.run(&["ls-files"]), "a\nb\nd");
}

#[test]
fn refuses_entries_that_cant_be_rebased() {
    let repo = TestRepo::new();
    let base = repo.head();
    repo.commit("b", "b", "add b");
    let git = repo.git();
    let (mut entries, _) = rebase_entries(&git, Some(&base)).unwrap();
    entries[0].action = RebaseAction::Squash;

    let error = interactive_rebase(&git, "true", Some(&base), &entries).unwrap_err();
    assert_eq!(
        error.to_string(),
        "The oldest commit has no commit below to be squashed into"
    );
    assert!(interactive_rebase(&git, "true", Some(&base), &[]).is_err());
}

#[test]
fn a_conflict_leaves_the_rebase_stopped_and_the_changes_stashed() {
    let repo = TestRepo::new();
    let b = repo.commit("a", "b", "b");
    repo.commit("a", "c", "c");
    repo.write("untracked", "new");
    let git = repo.git();
    let editor = repo.sequence_editor();

    // Swapping b and c makes c conflict on a.
    let result = rebase_and_edit_actions(&git, &editor, &format!("{b}^"), false, |todo| {
        let mut picks: Vec<String> = todo.into_iter().filter(|line| !line.is_empty()).collect();
        picks.reverse();
        picks
    });

    assert!(result.is_err());
    assert!(rebase_in_progress(&git).unwrap());
    assert_eq!(
        repo.run(&["stash", "list", "--format=%H"]).lines().count(),
        1
    );

    abort_rebase(&git, &CommandHistory::default()).unwrap();
    assert!(!rebase_in_progress(&git).unwrap());
}

#[test]
fn gives_the_changes_back_when_the_rebase_fails_to_start() {
    let repo = TestRepo::new();
    repo.write("a", "edited");
    let git = repo.git();

    let result = rebase_and_edit_actions(&git, "true", "no-such-commit", false, |todo| todo);

    assert!(result.is_err());
    assert_eq!(repo.run(&["status", "--porcelain"]), " M a");
    assert_eq!(repo.run(&["stash", "list"]), "");
}
