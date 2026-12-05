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
use crate::operation::absolute_git_dir;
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

fn shell_quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// Todo line amending the current commit with the message in `file`, then deleting it.
pub fn amend_from_file(file: &Path) -> String {
    let file = shell_quote(&file.to_string_lossy());
    format!("exec git commit --amend -F {file} && rm {file}")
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
    Ok(absolute_git_dir(git)?.join("rebase-merge").exists())
}

/// The stopped rebase, read from `rebase-merge`.
pub fn rebase_status(git: &Git) -> Result<Option<RebaseStatus>> {
    let rebase_dir = absolute_git_dir(git)?.join("rebase-merge");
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
    let todo_copy = absolute_git_dir(git)?.join(REBASE_TODO_COPY);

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
mod tests {
    use super::*;
    use crate::status::test_repo::TestRepo;

    fn strings(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|line| line.to_string()).collect()
    }

    // a ← b ← c ← d, and m merges c and x
    fn parent_shas_of(sha: &str) -> Option<Vec<String>> {
        let parents: &[&str] = match sha {
            "m" => &["c", "x"],
            "d" => &["c"],
            "c" => &["b"],
            "x" => &["b"],
            "b" => &["a"],
            "a" => &[],
            _ => return None,
        };
        Some(strings(parents))
    }

    fn chain(shas: &[&str]) -> Option<Vec<String>> {
        squashable_chain(&strings(shas), parent_shas_of)
    }

    #[test]
    fn orders_consecutive_commits_newest_first_whatever_the_selection_order() {
        assert_eq!(chain(&["b", "d", "c"]), Some(strings(&["d", "c", "b"])));
    }

    #[test]
    fn rejects_a_single_commit() {
        assert_eq!(chain(&["d"]), None);
    }

    #[test]
    fn rejects_commits_with_a_gap_between_them() {
        assert_eq!(chain(&["d", "b"]), None);
    }

    #[test]
    fn rejects_merges() {
        assert_eq!(chain(&["m", "c"]), None);
    }

    #[test]
    fn rejects_the_root_commit_there_is_nothing_to_rebase_from() {
        assert_eq!(chain(&["b", "a"]), None);
    }

    #[test]
    fn rejects_commits_that_are_not_loaded() {
        assert_eq!(chain(&["d", "zzz"]), None);
    }

    const AMEND: &str = "exec git commit --amend -F '/repo/.git/COMMIT_EDIT_MSG' && rm '/repo/.git/COMMIT_EDIT_MSG'";

    #[test]
    fn melds_the_chain_into_its_oldest_commit_then_amends_it_matching_abbreviated_shas() {
        let actions = strings(&[
            "pick bbbbbbb Oldest",
            "pick ccccccc Middle",
            "pick ddddddd Newest",
            "pick eeeeeee After",
        ]);
        let chain = strings(&["ddddddd1", "ccccccc1", "bbbbbbb1"]);
        assert_eq!(
            squash_actions(&actions, Path::new("/repo/.git"), &chain),
            strings(&[
                "pick bbbbbbb Oldest",
                "fixup ccccccc Middle",
                "fixup ddddddd Newest",
                AMEND,
                "pick eeeeeee After",
            ])
        );
    }

    #[test]
    fn writes_the_message_to_the_file_the_amend_reads() {
        let git_dir = tempfile::tempdir().unwrap();
        write_commit_message(git_dir.path(), "Squashed\n\nBody").unwrap();
        let written = std::fs::read_to_string(git_dir.path().join("COMMIT_EDIT_MSG")).unwrap();
        assert_eq!(written, "Squashed\n\nBody");
    }

    #[test]
    fn ignores_a_commit_whose_message_mentions_a_squashed_sha() {
        let actions = strings(&["pick ccccccc Old", "pick eeeeeee revert ddddddd"]);
        let chain = strings(&["ddddddd1", "ccccccc1"]);
        assert_eq!(
            squash_actions(&actions, Path::new("/repo/.git"), &chain),
            actions
        );
    }

    #[test]
    fn rewords_by_amending_after_the_picked_commit() {
        let actions = strings(&["pick aaaaaaa First", "pick bbbbbbb Second"]);
        assert_eq!(
            reword_commit_actions(&actions, Path::new("/repo/.git"), "aaaaaaa123"),
            strings(&["pick aaaaaaa First", AMEND, "pick bbbbbbb Second"])
        );
    }

    #[test]
    fn quotes_single_quotes_in_the_message_file_path() {
        assert_eq!(
            amend_from_file(Path::new("/it's/msg")),
            r"exec git commit --amend -F '/it'\''s/msg' && rm '/it'\''s/msg'"
        );
    }

    #[test]
    fn parses_a_todo_file_without_its_comments() {
        assert_eq!(
            parse_rebase_todo("pick a one\npick b two\n\n# Rebase a..b\n# Commands:\n"),
            strings(&["pick a one", "pick b two", ""])
        );
    }

    /// Does what GitGud's sequence editor does with the todo file.
    #[cfg(unix)]
    fn sequence_editor_script(dir: &Path) -> String {
        use std::os::unix::fs::PermissionsExt;
        let script = dir.join("sequence-editor");
        std::fs::write(
            &script,
            "#!/bin/sh\n\
             if [ -n \"$GITGUD_COPY_REBASE_TODO_TO\" ]; then cp \"$1\" \"$GITGUD_COPY_REBASE_TODO_TO\"; exit 1; fi\n\
             mv \"$GITGUD_MOVE_REBASE_TODO_FROM\" \"$1\"\n",
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        script.to_string_lossy().into_owned()
    }

    #[cfg(unix)]
    #[test]
    fn squashes_a_real_chain_through_the_sequence_editor() {
        let repo = TestRepo::new();
        let b = repo.commit("b", "b", "add b");
        let c = repo.commit("c", "c", "add c");
        let d = repo.commit("d", "d", "add d");
        let editor = sequence_editor_script(repo.root.path());
        let git = repo.git();
        let git_dir = absolute_git_dir(&git).unwrap();
        write_commit_message(&git_dir, "b, c and d").unwrap();

        let chain = strings(&[&d, &c, &b]);
        interactive_rebase(&git, &format!("{b}^"), false, &editor, |todo| {
            squash_actions(&todo, &git_dir, &chain)
        })
        .unwrap();

        assert_eq!(repo.run(&["log", "--format=%s"]), "b, c and d\nadd a");
        assert_eq!(repo.run(&["ls-files"]), "a\nb\nc\nd");
        assert!(!rebase_in_progress(&git).unwrap());
    }

    #[cfg(unix)]
    #[test]
    fn a_conflict_leaves_the_rebase_stopped_with_its_status() {
        let repo = TestRepo::new();
        let b = repo.commit("a", "b", "b");
        repo.commit("a", "c", "c");
        let editor = sequence_editor_script(repo.root.path());
        let git = repo.git();

        // Swapping b and c makes c conflict on a.
        let result = interactive_rebase(&git, &format!("{b}^"), false, &editor, |todo| {
            let mut picks: Vec<String> = todo.into_iter().filter(|line| !line.is_empty()).collect();
            picks.reverse();
            picks
        });

        assert!(result.is_err());
        let status = rebase_status(&git).unwrap().unwrap();
        assert_eq!(status.branch_name.as_deref(), Some("main"));
        assert_eq!(status.onto_sha, repo.run(&["rev-parse", &format!("{b}^")]));
        repo.run(&["rebase", "--abort"]);
        assert_eq!(rebase_status(&git).unwrap(), None);
    }

    #[test]
    fn refuses_to_start_while_a_rebase_is_stopped() {
        let repo = TestRepo::new();
        let git = repo.git();
        std::fs::create_dir(absolute_git_dir(&git).unwrap().join("rebase-merge")).unwrap();
        let result = interactive_rebase(&git, "HEAD", false, "true", |todo| todo);
        assert!(result.is_err());
    }
}
