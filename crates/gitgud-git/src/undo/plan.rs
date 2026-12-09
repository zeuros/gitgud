//! The git steps that undo or redo an action.

use super::*;

pub(super) fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| arg.to_string()).collect()
}

pub(super) fn step(args: &[&str]) -> UndoStep {
    UndoStep {
        args: strings(args),
        input_from: None,
        optional: false,
    }
}

// A stash is addressed by position, which moves around: resolved from its sha when the step runs.
pub(super) fn stash_placeholder(sha: &str) -> String {
    format!("{{stash:{sha}}}")
}

/// Replaces the stash placeholders of a step by `stash@{n}`, given `git stash list --format=%H`.
pub(super) fn resolve_stash_refs(args: &[String], stash_shas: &[String]) -> Result<Vec<String>> {
    args.iter()
        .map(|arg| {
            let Some(sha) = arg
                .strip_prefix("{stash:")
                .and_then(|rest| rest.strip_suffix('}'))
            else {
                return Ok(arg.clone());
            };
            match stash_shas.iter().position(|stash_sha| stash_sha == sha) {
                Some(index) => Ok(format!("stash@{{{index}}}")),
                None => Err(std::io::Error::other("This stash no longer exists").into()),
            }
        })
        .collect()
}

pub(super) fn needs_stash_list(steps: &[UndoStep]) -> bool {
    steps
        .iter()
        .any(|step| step.args.iter().any(|arg| arg.starts_with("{stash:")))
}

// Takes out of the working tree what applying a stash put there, and nothing else: git refuses if those changes were edited since.
pub(super) fn unapply_stash(sha: &str) -> Vec<UndoStep> {
    vec![
        UndoStep {
            input_from: Some(strings(&[
                "stash",
                "show",
                "-p",
                "--binary",
                "--include-untracked",
                sha,
            ])),
            ..step(&["apply", "-R"])
        },
        // What came back staged is still in the index.
        UndoStep {
            input_from: Some(strings(&["diff", "--name-only", &format!("{sha}^1"), sha])),
            ..step(&["reset", "-q", "--pathspec-from-file=-"])
        },
    ]
}

pub(super) fn store_stash(sha: &str, message: &str) -> UndoStep {
    step(&["stash", "store", "-m", message, sha])
}

/// The steps doing a journaled action again (`forward`) or reverting it.
pub(super) fn journal_steps(payload: &JournalPayload, forward: bool) -> Vec<UndoStep> {
    let (forward_steps, backward_steps) = match payload {
        // Stashing again would make another stash, which the actions to redo next wouldn't know.
        JournalPayload::Stash { sha, message } => (
            [unapply_stash(sha), vec![store_stash(sha, message)]].concat(),
            vec![step(&["stash", "pop", "--index", &stash_placeholder(sha)])],
        ),
        JournalPayload::StashPop { sha, message } => (
            vec![step(&["stash", "pop", &stash_placeholder(sha)])],
            [unapply_stash(sha), vec![store_stash(sha, message)]].concat(),
        ),
        JournalPayload::StashApply { sha } => {
            (vec![step(&["stash", "apply", sha])], unapply_stash(sha))
        }
        JournalPayload::StashDrop { sha, message } => (
            vec![step(&["stash", "drop", &stash_placeholder(sha)])],
            vec![store_stash(sha, message)],
        ),
        JournalPayload::BranchCreate { name, sha } => (
            vec![step(&["branch", name, sha])],
            vec![step(&["branch", "-D", name])],
        ),
        JournalPayload::BranchDelete {
            name,
            sha,
            upstream,
        } => {
            let mut restore = vec![step(&["branch", name, sha])];
            if let Some(upstream) = upstream {
                restore.push(UndoStep {
                    optional: true,
                    ..step(&["branch", &format!("--set-upstream-to={upstream}"), name])
                });
            }
            (vec![step(&["branch", "-D", name])], restore)
        }
        JournalPayload::BranchRename { from, to } => (
            vec![step(&["branch", "-m", from, to])],
            vec![step(&["branch", "-m", to, from])],
        ),
        // Refuses to move the checked out branch, which would leave the working tree behind.
        JournalPayload::BranchMove { name, from, to } => (
            vec![step(&["branch", "-f", name, to])],
            vec![step(&["branch", "-f", name, from])],
        ),
        JournalPayload::TagDelete { name, sha } => (
            vec![step(&["tag", "-d", name])],
            vec![step(&["update-ref", &format!("refs/tags/{name}"), sha])],
        ),
        // Pushes the commit (or annotated tag) the ref pointed to: it has to still be in this repository.
        JournalPayload::RemoteDelete {
            remote,
            refname,
            sha,
        } => (
            vec![step(&["push", remote, "--delete", refname])],
            vec![step(&["push", remote, &format!("{sha}:{refname}")])],
        ),
    };
    if forward {
        forward_steps
    } else {
        backward_steps
    }
}

// Puts things back as they were before `action`.
pub(super) fn restore_before(action: &ReflogAction, marker: Marker) -> Option<UndoPlan> {
    let verb = match marker {
        Marker::Undo => "Undo",
        Marker::Redo => "Redo",
    };
    let label = format!("{verb} {}", describe(action));
    let plan = |args: &[&str], fallback_args: Option<&[&str]>| UndoPlan {
        label: label.clone(),
        steps: vec![step(args)],
        fallback_steps: fallback_args.map(|args| vec![step(args)]),
        marker,
        reflog_action: Some(format!("gitgud {}: {}", marker.word(), action.subject)),
        journal: None,
    };

    if action.kind == UndoKind::Journal {
        let payload = parse_journal(&action.subject)?;
        // Our undo went backwards: reverting it is doing the action again.
        let forward = action.marker == Some(Marker::Undo);
        return Some(UndoPlan {
            label,
            steps: journal_steps(&payload, forward),
            fallback_steps: None,
            marker,
            reflog_action: None,
            journal: Some(payload),
        });
    }

    if action.kind == UndoKind::Checkout {
        let captures = CHECKOUT.captures(&action.subject)?;
        // Our undo of a checkout went the other way round.
        let target = if action.marker == Some(Marker::Undo) {
            &captures[2]
        } else {
            &captures[1]
        };
        return Some(plan(&["checkout", target], None));
    }

    let previous_sha = action.previous_sha.as_deref()?;
    if action.kind == UndoKind::RebaseInProgress {
        return None;
    }

    // --keep is --hard minus the data loss: it keeps local changes and refuses to overwrite them.
    let keep = ["reset", "--keep", previous_sha];
    let mixed = ["reset", "--mixed", previous_sha];

    // Undoing a commit hands its changes back staged. Redoing it takes them back wherever they ended up: still
    // there (--keep refuses, the files are already right), or discarded since (--keep restores them).
    Some(match action.kind {
        UndoKind::Commit if action.marker == Some(Marker::Undo) => plan(&keep, Some(&mixed)),
        UndoKind::Commit => plan(&["reset", "--soft", previous_sha], None),
        // The reflog doesn't tell --hard from --soft / --mixed resets. After the latter the files still hold what
        // the commits held, which --keep refuses to overwrite: moving HEAD and the index is then all there is to do.
        UndoKind::Reset => plan(&keep, Some(&mixed)),
        _ => plan(&keep, None),
    })
}

/// What undo reverts: the newest action not already undone.
pub fn plan_undo(reflog: &[ReflogEntry]) -> Option<UndoPlan> {
    let mut undone = 0;
    for action in to_actions(reflog) {
        if action.marker == Some(Marker::Undo) {
            undone += 1;
        } else if undone > 0 {
            undone -= 1;
        } else {
            return restore_before(&action, Marker::Undo);
        }
    }
    None
}

/// What redo reverts: the newest undo not already redone, as long as nothing else happened since.
pub fn plan_redo(reflog: &[ReflogEntry]) -> Option<UndoPlan> {
    let mut redone = 0;
    for action in to_actions(reflog) {
        match action.marker {
            Some(Marker::Redo) => redone += 1,
            None => return None,
            Some(Marker::Undo) if redone > 0 => redone -= 1,
            Some(Marker::Undo) => return restore_before(&action, Marker::Redo),
        }
    }
    None
}
