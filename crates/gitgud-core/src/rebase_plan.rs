//! Rewriting history through `git rebase -i`: rewording, squashing, fixups and the interactive rebase.
//!
//! Each takes GitGud's binary as `sequence_editor` (see `sequence_editor()`), sets local changes aside in a stash
//! for the time of the rebase, and leaves a rebase stopped on a conflict for the user to resolve.

use std::io;

use gitgud_git::interactive_rebase::{
    RebaseEntry, build_rebase_todo, invalid_rebase_reason, write_reword_messages,
};
use gitgud_git::rebase::{
    self, rebase_in_progress, reword_commit_actions, squash_actions, swap_actions,
    write_commit_message,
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

/// Exchanges `sha` and its parent `parent_sha` in the history.
pub fn swap_commits(git: &Git, sequence_editor: &str, sha: &str, parent_sha: &str) -> Result<()> {
    let base = parent_or_root(git, parent_sha)?;
    rebase_and_edit_actions(git, sequence_editor, &base, false, |todo| {
        swap_actions(&todo, sha, parent_sha)
    })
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
mod tests;
