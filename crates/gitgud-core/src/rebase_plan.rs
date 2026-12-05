//! Rewriting history through `git rebase -i`: rewording, squashing, fixups and the interactive rebase.
//!
//! Each takes GitGud's binary as `sequence_editor` (see `sequence_editor()`), sets local changes aside in a stash
//! for the time of the rebase, and leaves a rebase stopped on a conflict for the user to resolve.

use std::io;

use gitgud_git::interactive_rebase::{
    RebaseEntry, build_rebase_todo, invalid_rebase_reason, write_reword_messages,
};
use gitgud_git::rebase::{
    self, rebase_in_progress, reword_commit_actions, squash_actions, write_commit_message,
};
use gitgud_git::{Git, Result, sequence_editor, shell_pool};

use crate::history::{CommandHistory, git_action};

/// GitGud's binary, as `git rebase -i` runs it for its sequence editor (set at startup by
/// `sequence_editor::expose_binary_name`).
pub fn sequence_editor() -> Result<String> {
    shell_pool::env_var(sequence_editor::BINARY_NAME)
        .map(|name| name.to_string_lossy().into_owned())
        .ok_or_else(|| io::Error::other("GitGud's sequence editor isn't set up").into())
}

/// Rebases from `base` (a commit, or `--root`) with the todo `edit_todo` makes of git's own.
/// Local changes are stashed meanwhile; a conflict leaves the rebase stopped and them in the stash.
pub fn rebase_and_edit_actions(
    git: &Git,
    sequence_editor: &str,
    base: &str,
    autosquash: bool,
    edit_todo: impl FnOnce(Vec<String>) -> Vec<String>,
) -> Result<()> {
    let stash_sha = stash_local_changes(git)?;

    let rebased = rebase::interactive_rebase(git, base, autosquash, sequence_editor, edit_todo);
    if rebased.is_err() && rebase_in_progress(git)? {
        return rebased;
    }

    // Also on a failure that left nothing stopped: the changes go back where they were.
    let popped = match &stash_sha {
        Some(sha) => pop_stash(git, sha),
        None => Ok(()),
    };
    rebased.and(popped)
}

/// Gives a past commit `message`.
pub fn reword(git: &Git, sequence_editor: &str, sha: &str, message: &str) -> Result<()> {
    let git_dir = git.git_dirs()?.git_dir;
    // Written first: a failure stops here, with its own error, rather than in the middle of the rebase.
    write_commit_message(&git_dir, message)?;
    let base = parent_or_root(git, sha)?;
    rebase_and_edit_actions(git, sequence_editor, &base, false, |todo| {
        reword_commit_actions(&todo, &git_dir, sha)
    })
}

/// Melds `chain` (newest first, see `rebase::squashable_chain`) into its oldest commit, which gets `message`.
pub fn squash(git: &Git, sequence_editor: &str, chain: &[String], message: &str) -> Result<()> {
    let Some(oldest) = chain.last() else {
        return Err(io::Error::other("No commit to squash").into());
    };
    let git_dir = git.git_dirs()?.git_dir;
    write_commit_message(&git_dir, message)?;
    rebase_and_edit_actions(git, sequence_editor, &format!("{oldest}^"), false, |todo| {
        squash_actions(&todo, &git_dir, chain)
    })
}

/// Commits the staged changes as a fixup of `sha`, then squashes them into it.
pub fn fixup(git: &Git, history: &CommandHistory, sequence_editor: &str, sha: &str) -> Result<()> {
    git_action(git, history, &["commit", "--fixup", sha])?;
    let base = parent_or_root(git, sha)?;
    rebase_and_edit_actions(git, sequence_editor, &base, true, |todo| todo)
}

/// Rebases HEAD's commits onto `base` (all of HEAD's history without one) as `entries` (newest first, from
/// `interactive_rebase::rebase_entries`) say: git's own todo is replaced.
pub fn interactive_rebase(
    git: &Git,
    sequence_editor: &str,
    base: Option<&str>,
    entries: &[RebaseEntry],
) -> Result<()> {
    if entries.is_empty() {
        return Err(io::Error::other("No commit to rebase").into());
    }
    if let Some(reason) = invalid_rebase_reason(entries) {
        return Err(io::Error::other(reason).into());
    }
    let git_dir = git.git_dirs()?.git_dir;
    write_reword_messages(entries, &git_dir)?;
    rebase_and_edit_actions(
        git,
        sequence_editor,
        base.unwrap_or("--root"),
        false,
        |_| build_rebase_todo(entries, &git_dir),
    )
}

pub fn abort_rebase(git: &Git, history: &CommandHistory) -> Result<()> {
    git_action(git, history, &["rebase", "--abort"]).map(|_| ())
}

/// The commit to rebase from to rewrite `sha`: its parent, or `--root` for a root commit.
fn parent_or_root(git: &Git, sha: &str) -> Result<String> {
    let parent = format!("{sha}^");
    Ok(
        match git.run(&[
            "rev-parse",
            "-q",
            "--verify",
            &format!("{parent}^{{commit}}"),
        ]) {
            Ok(_) => parent,
            Err(_) => "--root".into(),
        },
    )
}

fn top_stash_sha(git: &Git) -> Option<String> {
    let sha = git
        .run(&["rev-parse", "-q", "--verify", "refs/stash"])
        .ok()?;
    Some(sha.trim().to_string())
}

/// Stashes local changes, untracked files included; the stash's sha, `None` when there was nothing to stash.
fn stash_local_changes(git: &Git) -> Result<Option<String>> {
    let previous_sha = top_stash_sha(git);
    git.run(&["stash", "push", "-u"])?;
    let sha = top_stash_sha(git);
    Ok(sha.filter(|sha| Some(sha) != previous_sha.as_ref()))
}

/// Pops a stash by sha: others may have been pushed or dropped since it was made.
fn pop_stash(git: &Git, sha: &str) -> Result<()> {
    let stash_shas = git.run(&["stash", "list", "--format=%H"])?;
    let Some(index) = stash_shas.lines().position(|line| line.trim() == sha) else {
        return Err(io::Error::other(format!(
            "The stash {} holding your changes is gone, no other stash was popped",
            gitgud_git::commit::short(sha)
        ))
        .into());
    };
    git.run(&["stash", "pop", &format!("stash@{{{index}}}")])?;
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use gitgud_git::interactive_rebase::{RebaseAction, rebase_entries};

    use super::*;
    use crate::test_repo::TestRepo;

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
}
