//! Rebases run through GitGud's sequence editor, and the todo edits for reword and squash.
//!
//! The flow, with GitGud's own binary as `GIT_SEQUENCE_EDITOR`:
//! 1. `git rebase -i` writes `git-rebase-todo` and calls the editor, which copies it to
//!    `COPY_REBASE_TODO_TO` and exits 1: git cancels the rebase, the app reads the copy.
//! 2. The app edits the todo, writes it to `MOVE_REBASE_TODO_FROM` and runs `git rebase -i` again:
//!    the editor moves it over `git-rebase-todo` and exits 0, git runs it.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::git::NOOP_EDITOR;
use crate::git_path::amend_from_file;
use crate::{Error, Git, Result};

pub const COPY_REBASE_TODO_TO: &str = "GITGUD_COPY_REBASE_TODO_TO";
pub const MOVE_REBASE_TODO_FROM: &str = "GITGUD_MOVE_REBASE_TODO_FROM";

/// Where the todo goes between the app and the sequence editor, inside the git dir.
const REBASE_TODO_COPY: &str = "gitgud-rebase-todo";

/// Length of the abbreviated shas matched against todo lines.
const SHORT_SHA_LENGTH: usize = 6;

/// The file the amend lines of `reword_commit_actions` and `squash_actions` read the message from.
pub fn commit_message_file(git_dir: &Path) -> PathBuf {
    git_dir.join("COMMIT_EDIT_MSG")
}

/// Writes the message those amend lines read: to do before the rebase starts.
pub fn write_commit_message(git_dir: &Path, message: &str) -> io::Result<()> {
    std::fs::write(commit_message_file(git_dir), message)
}

/// Follows the line picking `sha` with an amend giving it the message of `write_commit_message`.
pub fn reword_commit_actions(actions: &[String], git_dir: &Path, sha: &str) -> Vec<String> {
    let amend = amend_from_file(&commit_message_file(git_dir));
    let short_sha = &sha[..sha.len().min(SHORT_SHA_LENGTH)];
    actions
        .iter()
        .flat_map(|action| {
            if action.contains(short_sha) {
                vec![action.clone(), amend.clone()]
            } else {
                vec![action.clone()]
            }
        })
        .collect()
}

/// The selected commits newest first, when they form a chain of non-merge commits with a parent
/// to rebase from. `parent_shas_of` gives a loaded commit's parents, `None` when it isn't loaded.
pub fn squashable_chain(
    shas: &[String],
    parent_shas_of: impl Fn(&str) -> Option<Vec<String>>,
) -> Option<Vec<String>> {
    if shas.len() < 2 {
        return None;
    }
    let mut parent_of = Vec::with_capacity(shas.len());
    for sha in shas {
        match parent_shas_of(sha)?.as_slice() {
            [parent] => parent_of.push((sha.as_str(), parent.clone())),
            _ => return None,
        }
    }

    // The newest is no other selected commit's parent.
    let mut newest = shas
        .iter()
        .filter(|sha| !parent_of.iter().any(|(_, parent)| parent == *sha));
    let (Some(newest), None) = (newest.next(), newest.next()) else {
        return None;
    };

    let mut chain = vec![newest.clone()];
    while chain.len() < shas.len() {
        let current = chain.last()?;
        let (_, parent) = parent_of.iter().find(|(sha, _)| sha == current)?;
        if !shas.contains(parent) {
            return None;
        }
        chain.push(parent.clone());
    }
    Some(chain)
}

/// Exchanges the lines picking `sha` and `other_sha`; unchanged unless both are there.
pub fn swap_actions(actions: &[String], sha: &str, other_sha: &str) -> Vec<String> {
    let mut actions = actions.to_vec();
    let line = actions.iter().position(|action| acts_on(action, sha));
    let other_line = actions.iter().position(|action| acts_on(action, other_sha));
    if let (Some(line), Some(other_line)) = (line, other_line) {
        actions.swap(line, other_line);
    }
    actions
}

/// Whether a todo line picks `sha`: todo lines hold abbreviated shas.
fn acts_on(action: &str, sha: &str) -> bool {
    action
        .split(' ')
        .nth(1)
        .is_some_and(|action_sha| !action_sha.is_empty() && sha.starts_with(action_sha))
}

/// Melds `chain` (newest first) into its oldest commit, then gives it the message of `write_commit_message`.
pub fn squash_actions(actions: &[String], git_dir: &Path, chain: &[String]) -> Vec<String> {
    let amend = amend_from_file(&commit_message_file(git_dir));
    let melded = &chain[..chain.len().saturating_sub(1)];
    actions
        .iter()
        .flat_map(|action| {
            if !melded.iter().any(|sha| acts_on(action, sha)) {
                return vec![action.clone()];
            }
            let fixup = match action.strip_prefix("pick ") {
                Some(rest) => format!("fixup {rest}"),
                None => action.clone(),
            };
            if acts_on(action, &chain[0]) {
                vec![fixup, amend.clone()]
            } else {
                vec![fixup]
            }
        })
        .collect()
}

/// The todo lines of a todo file, comments left out.
pub fn parse_rebase_todo(contents: &str) -> Vec<String> {
    contents
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with('#'))
        .map(str::to_string)
        .collect()
}

/// Where a stopped rebase is: the branch being rebased and the commit it goes onto.
#[derive(Clone, Debug, PartialEq)]
pub struct RebaseStatus {
    /// `None` when rebasing a detached HEAD.
    pub branch_name: Option<String>,
    pub onto_sha: String,
}

pub fn rebase_in_progress(git: &Git) -> Result<bool> {
    Ok(git.git_dirs()?.git_dir.join("rebase-merge").exists())
}

/// The stopped rebase, read from `rebase-merge`.
pub fn rebase_status(git: &Git) -> Result<Option<RebaseStatus>> {
    let rebase_dir = git.git_dirs()?.git_dir.join("rebase-merge");
    if !rebase_dir.exists() {
        return Ok(None);
    }
    let read = |name: &str| {
        std::fs::read_to_string(rebase_dir.join(name))
            .map(|contents| contents.trim().to_string())
            .unwrap_or_default()
    };
    let head_name = read("head-name");
    Ok(Some(RebaseStatus {
        branch_name: head_name.strip_prefix("refs/heads/").map(str::to_string),
        onto_sha: read("onto"),
    }))
}

/// Rebases from `base` (a commit, or `--root`) with the todo `edit_todo` makes of git's own.
/// `sequence_editor` is GitGud's binary; a conflict leaves the rebase stopped.
pub fn interactive_rebase(
    git: &Git,
    base: &str,
    autosquash: bool,
    sequence_editor: &str,
    edit_todo: impl FnOnce(Vec<String>) -> Vec<String>,
) -> Result<()> {
    if rebase_in_progress(git)? {
        return Err(io::Error::other("a rebase is already in progress").into());
    }
    let todo_copy = git.git_dirs()?.git_dir.join(REBASE_TODO_COPY);

    // Emptied first: still empty afterwards, the editor never ran and git's error is reported.
    std::fs::write(&todo_copy, "")?;
    let first_run = run_rebase(
        git,
        base,
        autosquash,
        sequence_editor,
        COPY_REBASE_TODO_TO,
        &todo_copy,
    );
    let todo = std::fs::read_to_string(&todo_copy)?;
    if todo.trim().is_empty() {
        first_run?;
        return Err(Error::Parse(
            "git rebase ran without calling the sequence editor".into(),
        ));
    }

    let edited_todo = edit_todo(parse_rebase_todo(&todo)).join("\n");
    std::fs::write(&todo_copy, edited_todo)?;
    run_rebase(
        git,
        base,
        autosquash,
        sequence_editor,
        MOVE_REBASE_TODO_FROM,
        &todo_copy,
    )
}

// --empty=drop: a commit the rebase empties would stop it otherwise.
fn run_rebase(
    git: &Git,
    base: &str,
    autosquash: bool,
    sequence_editor: &str,
    todo_variable: &str,
    todo_copy: &Path,
) -> Result<()> {
    let mut args = vec!["rebase", "-i", "--empty=drop"];
    if autosquash {
        args.push("--autosquash");
    }
    args.push(base);
    let output = Command::new(&git.bin)
        .args(&args)
        .current_dir(&git.cwd)
        .env("GIT_EDITOR", NOOP_EDITOR)
        .env("GIT_SEQUENCE_EDITOR", sequence_editor)
        .env(todo_variable, todo_copy)
        .output()?;
    if !output.status.success() {
        return Err(Error::Git {
            args: args.iter().map(|arg| arg.to_string()).collect(),
            status: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests;
