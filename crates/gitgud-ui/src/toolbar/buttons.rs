//! What each toolbar button does and when it applies: pure functions of the repository and the facts loaded for it.

use std::time::Duration;

use egui::{Key, KeyboardShortcut, Modifiers};
use gitgud_core::repos::{Refresh, Repo};
use gitgud_git::operation::GitOperation;
use gitgud_git::remote::Remote;

use super::facts::Facts;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolbarAction {
    Push,
    Pull,
    Fetch,
    Stash,
    Pop,
    Undo,
    Redo,
    ContinueOperation,
    SkipOperation,
    AbortOperation,
    Refresh,
    ShellHistory,
    Settings,
}

/// The keyboard shortcuts, the ones with Shift first: egui matches a shortcut whatever extra Shift is held.
pub const SHORTCUTS: [(KeyboardShortcut, ToolbarAction); 11] = [
    (shift_command(Key::H), ToolbarAction::ShellHistory),
    (shift_command(Key::P), ToolbarAction::Pull),
    (shift_command(Key::F), ToolbarAction::Fetch),
    (shift_command(Key::S), ToolbarAction::Stash),
    (shift_command(Key::U), ToolbarAction::Pop),
    (shift_command(Key::Z), ToolbarAction::Redo),
    (command(Key::P), ToolbarAction::Push),
    (command(Key::Z), ToolbarAction::Undo),
    (command(Key::Y), ToolbarAction::Redo),
    (command(Key::Comma), ToolbarAction::Settings),
    (
        KeyboardShortcut::new(Modifiers::NONE, Key::F5),
        ToolbarAction::Refresh,
    ),
];

const fn command(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::COMMAND, key)
}

const fn shift_command(key: Key) -> KeyboardShortcut {
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), key)
}

/// The first shortcut of `action`, for its tooltip.
pub fn shortcut_of(action: ToolbarAction) -> Option<KeyboardShortcut> {
    SHORTCUTS
        .iter()
        .find(|(_, shortcut_action)| *shortcut_action == action)
        .map(|(shortcut, _)| *shortcut)
}

/// The buttons shown while `operation` is stopped in progress.
pub fn operation_actions(operation: GitOperation) -> Vec<ToolbarAction> {
    let mut actions = vec![ToolbarAction::ContinueOperation];
    if operation.can_skip() {
        actions.push(ToolbarAction::SkipOperation);
    }
    actions.push(ToolbarAction::AbortOperation);
    actions
}

/// Whether `action` applies; nothing does while another toolbar action runs, except a refresh.
pub fn is_enabled(
    action: ToolbarAction,
    repo: &Repo,
    facts: &Facts,
    running: Option<ToolbarAction>,
) -> bool {
    if matches!(
        action,
        ToolbarAction::Refresh | ToolbarAction::ShellHistory | ToolbarAction::Settings
    ) {
        return true;
    }
    if running.is_some() {
        return false;
    }
    let data = repo.data();
    let operation = data.operation_in_progress;
    let has_changes = data.work_dir_status.has_changes();
    match action {
        ToolbarAction::Push => {
            operation.is_none()
                && repo.head_branch().is_some_and(|branch| branch.upstream.is_some())
                // Behind its upstream, git would reject it: reconciling asks how (P5).
                && facts.head_counts.is_none_or(|counts| counts.behind == 0)
        }
        ToolbarAction::Pull => operation.is_none() && head_upstream_exists(repo),
        ToolbarAction::Fetch => !data.remotes.is_empty(),
        ToolbarAction::Stash => operation.is_none() && has_changes,
        ToolbarAction::Pop => operation.is_none() && !data.stashes.is_empty(),
        ToolbarAction::Undo => operation.is_none() && facts.undo.undo_label.is_some(),
        ToolbarAction::Redo => operation.is_none() && facts.undo.redo_label.is_some(),
        // With nothing left to commit, git refuses to continue and suggests skipping.
        ToolbarAction::ContinueOperation => operation.is_some_and(|operation| {
            data.work_dir_status.conflicted.is_empty() && (!operation.can_skip() || has_changes)
        }),
        ToolbarAction::SkipOperation => operation.is_some_and(GitOperation::can_skip),
        ToolbarAction::AbortOperation => operation.is_some(),
        ToolbarAction::Refresh | ToolbarAction::ShellHistory | ToolbarAction::Settings => true,
    }
}

/// The git command `action` runs, and what it makes outdated; `None` for undo, redo and refresh, which aren't one command.
pub fn git_command(action: ToolbarAction, repo: &Repo) -> Option<(Vec<String>, Refresh)> {
    let strings = |args: &[&str]| args.iter().map(|arg| arg.to_string()).collect();
    let operation = || repo.data().operation_in_progress.map(operation_command);
    let command = match action {
        ToolbarAction::Push => {
            let branch = repo.head_branch()?;
            let (remote, remote_branch) =
                split_upstream(branch.upstream.as_deref()?, &repo.data().remotes)?;
            let refspec = format!("{}:{remote_branch}", branch.name);
            (
                strings(&["push", remote, &refspec]),
                Refresh::LogsAndBranches,
            )
        }
        ToolbarAction::Pull => (strings(&["pull"]), Refresh::All),
        // --prune also forgets the branches deleted on the remote.
        ToolbarAction::Fetch => (strings(&["fetch", "--prune"]), Refresh::LogsAndBranches),
        ToolbarAction::Stash => (strings(&["stash", "push", "-u"]), Refresh::All),
        ToolbarAction::Pop => (strings(&["stash", "pop"]), Refresh::All),
        ToolbarAction::ContinueOperation => (strings(&[operation()?, "--continue"]), Refresh::All),
        ToolbarAction::SkipOperation => (strings(&[operation()?, "--skip"]), Refresh::All),
        ToolbarAction::AbortOperation => (strings(&[operation()?, "--abort"]), Refresh::All),
        ToolbarAction::Undo
        | ToolbarAction::Redo
        | ToolbarAction::Refresh
        | ToolbarAction::ShellHistory
        | ToolbarAction::Settings => return None,
    };
    Some(command)
}

/// The action still running at the start of a frame: a git command until the app has nothing left to run or
/// load, undo and redo until their thread answers.
pub fn still_running(
    running: Option<ToolbarAction>,
    is_refreshing: bool,
    undo_answered: bool,
) -> Option<ToolbarAction> {
    match running? {
        ToolbarAction::Undo | ToolbarAction::Redo if undo_answered => None,
        ToolbarAction::Undo | ToolbarAction::Redo => running,
        _ if is_refreshing => running,
        _ => None,
    }
}

/// `git <command> --continue` and the like.
pub fn operation_command(operation: GitOperation) -> &'static str {
    match operation {
        GitOperation::Rebase => "rebase",
        GitOperation::CherryPick => "cherry-pick",
        GitOperation::Revert => "revert",
        GitOperation::Merge => "merge",
    }
}

/// `origin/feature/x` as remote and branch, the longest known remote name winning: a remote's name may hold `/`.
pub fn split_upstream<'a>(upstream: &'a str, remotes: &[Remote]) -> Option<(&'a str, &'a str)> {
    let known_remote = remotes
        .iter()
        .filter(|remote| {
            upstream
                .strip_prefix(remote.name.as_str())
                .is_some_and(|rest| rest.starts_with('/'))
        })
        .map(|remote| remote.name.len())
        .max();
    match known_remote {
        Some(length) => Some((&upstream[..length], &upstream[length + 1..])),
        None => upstream.split_once('/'),
    }
}

/// "12s ago", "3m ago", "5h ago", "2d ago".
pub fn ago(elapsed: Duration) -> String {
    let seconds = elapsed.as_secs();
    match seconds {
        0..60 => format!("{seconds}s ago"),
        60..3600 => format!("{}m ago", seconds / 60),
        3600..86400 => format!("{}h ago", seconds / 3600),
        _ => format!("{}d ago", seconds / 86400),
    }
}

/// The checked out branch has an upstream that still exists: a gone upstream can't be pulled.
fn head_upstream_exists(repo: &Repo) -> bool {
    let Some(upstream) = repo
        .head_branch()
        .and_then(|branch| branch.upstream.as_deref())
    else {
        return false;
    };
    repo.data()
        .branches
        .iter()
        .any(|branch| branch.is_remote() && branch.name == upstream)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitgud_core::ahead_behind::AheadBehind;
    use gitgud_core::undo::UndoState;
    use gitgud_git::branch::{Branch, BranchType};
    use gitgud_git::stash::Stash;
    use gitgud_git::status::{FileStatusKind, WorkDirStatus, WorkingDirectoryFileChange};

    fn branch(name: &str, branch_type: BranchType, upstream: Option<&str>) -> Branch {
        let ref_name = match branch_type {
            BranchType::Local => format!("refs/heads/{name}"),
            BranchType::Remote => format!("refs/remotes/{name}"),
        };
        Branch {
            name: name.to_string(),
            upstream: upstream.map(str::to_string),
            tip_sha: "a".repeat(40),
            branch_type,
            ref_name,
            is_head_pointed: branch_type == BranchType::Local,
        }
    }

    fn remote(name: &str) -> Remote {
        Remote {
            name: name.to_string(),
            url: format!("https://example.com/{name}.git"),
        }
    }

    fn change(path: &str) -> WorkingDirectoryFileChange {
        WorkingDirectoryFileChange {
            path: path.to_string(),
            kind: FileStatusKind::Modified,
            old_path: None,
            staged: false,
            unmerged: None,
        }
    }

    fn stash() -> Stash {
        Stash {
            sha: "c".repeat(40),
            stash_ref: "stash@{0}".into(),
            summary: "WIP on main".into(),
            parent_shas: vec![],
            author_name: "Ada".into(),
            author_email: "ada@example.com".into(),
            author_timestamp: 0,
            committer_timestamp: 0,
        }
    }

    /// `main` checked out, tracking `origin/main`, which exists.
    fn tracking_repo() -> Repo {
        let mut repo = Repo::new("/repo");
        repo.update_data(|data| {
            data.branches = vec![
                branch("main", BranchType::Local, Some("origin/main")),
                branch("origin/main", BranchType::Remote, None),
            ];
            data.remotes = vec![remote("origin")];
        });
        repo
    }

    fn enabled(action: ToolbarAction, repo: &Repo) -> bool {
        is_enabled(action, repo, &Facts::default(), None)
    }

    fn args(action: ToolbarAction, repo: &Repo) -> Vec<String> {
        git_command(action, repo).unwrap().0
    }

    #[test]
    fn pushes_the_head_branch_to_its_upstream() {
        let repo = tracking_repo();
        assert!(enabled(ToolbarAction::Push, &repo));
        assert_eq!(
            git_command(ToolbarAction::Push, &repo),
            Some((
                vec!["push".into(), "origin".into(), "main:main".into()],
                Refresh::LogsAndBranches
            ))
        );
    }

    #[test]
    fn without_upstream_neither_push_nor_pull_applies() {
        let mut repo = tracking_repo();
        repo.update_data(|data| data.branches = vec![branch("main", BranchType::Local, None)]);
        assert!(!enabled(ToolbarAction::Push, &repo));
        assert!(!enabled(ToolbarAction::Pull, &repo));
        assert_eq!(git_command(ToolbarAction::Push, &repo), None);
    }

    #[test]
    fn a_detached_head_neither_pushes_nor_pulls() {
        let mut repo = tracking_repo();
        repo.update_data(|data| {
            data.branches[0].is_head_pointed = false;
            data.detached_head_sha = Some("b".repeat(40));
        });
        assert!(!enabled(ToolbarAction::Push, &repo));
        assert!(!enabled(ToolbarAction::Pull, &repo));
    }

    #[test]
    fn a_gone_upstream_is_pushed_again_but_not_pulled() {
        let mut repo = tracking_repo();
        repo.update_data(|data| data.branches.truncate(1));
        assert!(enabled(ToolbarAction::Push, &repo));
        assert!(!enabled(ToolbarAction::Pull, &repo));
    }

    #[test]
    fn behind_its_upstream_the_branch_is_pulled_not_pushed() {
        let repo = tracking_repo();
        let behind = Facts {
            head_counts: Some(AheadBehind {
                ahead: 1,
                behind: 2,
            }),
            ..Facts::default()
        };
        assert!(!is_enabled(ToolbarAction::Push, &repo, &behind, None));
        assert!(is_enabled(ToolbarAction::Pull, &repo, &behind, None));
        assert_eq!(args(ToolbarAction::Pull, &repo), ["pull"]);
    }

    #[test]
    fn splits_an_upstream_on_the_longest_remote_name() {
        let remotes = [remote("origin"), remote("team/origin")];
        assert_eq!(
            split_upstream("team/origin/feature/x", &remotes),
            Some(("team/origin", "feature/x"))
        );
        assert_eq!(
            split_upstream("origin/main", &remotes),
            Some(("origin", "main"))
        );
        // Remotes not loaded yet: the first segment.
        assert_eq!(
            split_upstream("upstream/dev", &[]),
            Some(("upstream", "dev"))
        );
    }

    #[test]
    fn stashes_only_changes_and_pops_only_stashes() {
        let mut repo = tracking_repo();
        assert!(!enabled(ToolbarAction::Stash, &repo));
        assert!(!enabled(ToolbarAction::Pop, &repo));

        repo.update_data(|data| {
            data.work_dir_status.unstaged = vec![change("a.txt")];
            data.stashes = vec![stash()];
        });
        assert!(enabled(ToolbarAction::Stash, &repo));
        assert!(enabled(ToolbarAction::Pop, &repo));
        assert_eq!(args(ToolbarAction::Stash, &repo), ["stash", "push", "-u"]);
        assert_eq!(args(ToolbarAction::Pop, &repo), ["stash", "pop"]);
    }

    #[test]
    fn fetches_and_prunes_when_there_is_a_remote() {
        let mut repo = tracking_repo();
        assert!(enabled(ToolbarAction::Fetch, &repo));
        assert_eq!(args(ToolbarAction::Fetch, &repo), ["fetch", "--prune"]);
        repo.update_data(|data| data.remotes.clear());
        assert!(!enabled(ToolbarAction::Fetch, &repo));
    }

    #[test]
    fn undo_and_redo_follow_their_plans() {
        let repo = tracking_repo();
        let facts = Facts {
            undo: UndoState {
                undo_label: Some("Undo commit: add b".into()),
                redo_label: None,
            },
            ..Facts::default()
        };
        assert!(is_enabled(ToolbarAction::Undo, &repo, &facts, None));
        assert!(!is_enabled(ToolbarAction::Redo, &repo, &facts, None));
        assert_eq!(git_command(ToolbarAction::Undo, &repo), None);
    }

    #[test]
    fn nothing_runs_while_another_action_does() {
        let mut repo = tracking_repo();
        repo.update_data(|data| data.work_dir_status.unstaged = vec![change("a.txt")]);
        let running = Some(ToolbarAction::Fetch);
        assert!(!is_enabled(
            ToolbarAction::Stash,
            &repo,
            &Facts::default(),
            running
        ));
        assert!(!is_enabled(
            ToolbarAction::Push,
            &repo,
            &Facts::default(),
            running
        ));
        assert!(is_enabled(
            ToolbarAction::Refresh,
            &repo,
            &Facts::default(),
            running
        ));
    }

    #[test]
    fn an_operation_in_progress_disables_the_others() {
        let mut repo = tracking_repo();
        repo.update_data(|data| {
            data.operation_in_progress = Some(GitOperation::Rebase);
            data.work_dir_status.unstaged = vec![change("a.txt")];
            data.stashes = vec![stash()];
        });
        for action in [
            ToolbarAction::Push,
            ToolbarAction::Pull,
            ToolbarAction::Stash,
            ToolbarAction::Pop,
        ] {
            assert!(!enabled(action, &repo), "{action:?}");
        }
        assert!(enabled(ToolbarAction::Fetch, &repo));
    }

    #[test]
    fn continues_skips_or_aborts_the_operation() {
        let mut repo = tracking_repo();
        repo.update_data(|data| {
            data.operation_in_progress = Some(GitOperation::CherryPick);
            data.work_dir_status.staged = vec![change("a.txt")];
        });
        assert_eq!(
            operation_actions(GitOperation::CherryPick),
            [
                ToolbarAction::ContinueOperation,
                ToolbarAction::SkipOperation,
                ToolbarAction::AbortOperation
            ]
        );
        assert!(enabled(ToolbarAction::ContinueOperation, &repo));
        assert_eq!(
            git_command(ToolbarAction::ContinueOperation, &repo),
            Some((
                vec!["cherry-pick".into(), "--continue".into()],
                Refresh::All
            ))
        );
        assert_eq!(
            args(ToolbarAction::SkipOperation, &repo),
            ["cherry-pick", "--skip"]
        );
        assert_eq!(
            args(ToolbarAction::AbortOperation, &repo),
            ["cherry-pick", "--abort"]
        );
    }

    #[test]
    fn conflicts_or_nothing_to_commit_block_continuing() {
        let mut repo = tracking_repo();
        repo.update_data(|data| {
            data.operation_in_progress = Some(GitOperation::Rebase);
            data.work_dir_status = WorkDirStatus::default();
        });
        // Nothing left to commit: git suggests skipping.
        assert!(!enabled(ToolbarAction::ContinueOperation, &repo));
        assert!(enabled(ToolbarAction::SkipOperation, &repo));

        repo.update_data(|data| data.work_dir_status.conflicted = vec![change("a.txt")]);
        assert!(!enabled(ToolbarAction::ContinueOperation, &repo));
    }

    #[test]
    fn a_merge_continues_without_changes_and_has_no_skip() {
        let mut repo = tracking_repo();
        repo.update_data(|data| data.operation_in_progress = Some(GitOperation::Merge));
        assert_eq!(
            operation_actions(GitOperation::Merge),
            [
                ToolbarAction::ContinueOperation,
                ToolbarAction::AbortOperation
            ]
        );
        assert!(enabled(ToolbarAction::ContinueOperation, &repo));
        assert!(!enabled(ToolbarAction::SkipOperation, &repo));
        assert_eq!(
            args(ToolbarAction::AbortOperation, &repo),
            ["merge", "--abort"]
        );
    }

    #[test]
    fn a_git_command_runs_until_the_app_is_idle_and_undo_until_it_answers() {
        let fetch = Some(ToolbarAction::Fetch);
        assert_eq!(still_running(fetch, true, false), fetch);
        assert_eq!(still_running(fetch, false, false), None);

        let undo = Some(ToolbarAction::Undo);
        assert_eq!(still_running(undo, false, false), undo);
        assert_eq!(still_running(undo, true, true), None);
        assert_eq!(still_running(None, true, true), None);
    }

    #[test]
    fn shift_shortcuts_come_before_their_plain_key() {
        for (index, (shortcut, _)) in SHORTCUTS.iter().enumerate() {
            let shadowed_by_earlier = SHORTCUTS[..index].iter().any(|(earlier, _)| {
                earlier.logical_key == shortcut.logical_key
                    && shortcut.modifiers.shift
                    && !earlier.modifiers.shift
            });
            assert!(!shadowed_by_earlier, "{shortcut:?}");
        }
        assert_eq!(
            shortcut_of(ToolbarAction::Redo),
            Some(shift_command(Key::Z))
        );
    }

    #[test]
    fn tells_how_long_ago() {
        assert_eq!(ago(Duration::from_secs(5)), "5s ago");
        assert_eq!(ago(Duration::from_secs(150)), "2m ago");
        assert_eq!(ago(Duration::from_secs(7200)), "2h ago");
        assert_eq!(ago(Duration::from_secs(3 * 86400)), "3d ago");
    }
}
