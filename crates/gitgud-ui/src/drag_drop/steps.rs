//! The git commands of a drop action.

use super::*;

/// What running a push does: push, or ask first when the remote branch has commits the local one lacks.
#[derive(Debug, PartialEq)]
pub enum PushPlan {
    Push,
    BehindRemote { is_diverged: bool },
}

pub fn push_plan(local_tip_sha: &str, remote_tip_sha: Option<&str>, logs: &IndexedLog) -> PushPlan {
    let Some(remote_tip_sha) = remote_tip_sha else {
        return PushPlan::Push;
    };
    let behind = count_commits_not_in(remote_tip_sha, local_tip_sha, logs) > 0;
    if !behind {
        return PushPlan::Push;
    }
    let ahead = count_commits_not_in(local_tip_sha, remote_tip_sha, logs) > 0;
    PushPlan::BehindRemote { is_diverged: ahead }
}

/// The git commands running `action`, one after the other.
pub fn git_steps(action: &DropAction, head_branch_name: Option<&str>) -> Vec<Vec<String>> {
    let is_head = |branch: &str| head_branch_name == Some(branch);
    let step = |args: &[&str]| args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>();
    match action {
        // git won't fetch into the checked out branch; `fetch .` refuses updates that aren't fast-forwards
        DropAction::FastForward { branch, to } if is_head(branch) => {
            vec![step(&["merge", "--ff-only", to])]
        }
        DropAction::FastForward { branch, to } => {
            vec![step(&["fetch", ".", &format!("{to}:{branch}")])]
        }
        // the menu offers the fast-forward apart, so a merge always makes a merge commit
        DropAction::Merge { source, target } if is_head(target) => {
            vec![step(&["merge", "--no-ff", source])]
        }
        DropAction::Merge { source, target } => vec![
            step(&["checkout", target]),
            step(&["merge", "--no-ff", source]),
        ],
        DropAction::Rebase { branch, onto } if is_head(branch) => {
            vec![step(&["rebase", "--autostash", "--empty=drop", onto])]
        }
        DropAction::Rebase { branch, onto } => {
            vec![step(&[
                "rebase",
                "--autostash",
                "--empty=drop",
                onto,
                branch,
            ])]
        }
        DropAction::Reset { branch, to } if is_head(branch) => {
            vec![step(&["reset", "--keep", to])]
        }
        DropAction::Reset { branch, to } => vec![step(&["branch", "-f", branch, to])],
        DropAction::MoveTag { tag, to } => vec![step(&["tag", "-f", tag, to])],
        DropAction::Push { branch, remote_ref } => {
            let remote = parse_remote(remote_ref);
            vec![step(&[
                "push",
                &remote.remote,
                &format!("{branch}:{}", remote.branch),
            ])]
        }
        DropAction::InteractiveRebase { .. } => Vec::new(),
    }
}

pub(super) fn folder_name(path: &str) -> &str {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
}
