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
        push_target: upstream.map(str::to_string),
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
fn pushes_the_head_branch_to_its_push_target_on_another_remote() {
    let mut repo = tracking_repo();
    repo.update_data(|data| {
        data.branches[0].push_target = Some("fork/main".into());
        data.remotes.push(remote("fork"));
    });
    assert_eq!(
        args(ToolbarAction::Push, &repo),
        ["push", "fork", "main:main"]
    );
}

#[test]
fn without_upstream_a_push_target_is_pushed_and_set_as_upstream() {
    let mut repo = tracking_repo();
    repo.update_data(|data| {
        data.branches[0].upstream = None;
        data.branches[0].push_target = Some("fork/main".into());
        data.remotes.push(remote("fork"));
    });
    assert!(enabled(ToolbarAction::Push, &repo));
    assert_eq!(
        args(ToolbarAction::Push, &repo),
        ["push", "--set-upstream", "fork", "main:main"]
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
fn behind_its_upstream_the_branch_is_pulled_or_reconciled() {
    let repo = tracking_repo();
    let behind = Facts {
        push_counts: Some(AheadBehind {
            ahead: 1,
            behind: 2,
        }),
        ..Facts::default()
    };
    assert!(is_enabled(ToolbarAction::Push, &repo, &behind, None));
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
fn conflicts_without_an_operation_can_be_aborted_keeping_the_stash() {
    let mut repo = tracking_repo();
    assert!(!enabled(ToolbarAction::AbortStashApply, &repo));
    repo.update_data(|data| data.work_dir_status.conflicted = vec![change("a.txt")]);
    assert!(enabled(ToolbarAction::AbortStashApply, &repo));
    let steps = abort_stash_apply_steps(&["a.txt".into(), "new.txt".into()], &["a.txt".into()]);
    assert_eq!(
        steps,
        [
            vec!["reset", "-q", "--", "a.txt", "new.txt"],
            vec!["checkout", "HEAD", "--", "a.txt"],
            vec!["clean", "-fq", "--", "new.txt"],
        ]
    );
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

#[test]
fn a_git_command_started_elsewhere_moves_its_button() {
    let action = |args: &[&str]| {
        action_of_command(&args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>())
    };
    assert_eq!(
        action(&["push", "--force-with-lease", "origin", "main:main"]),
        Some(ToolbarAction::Push)
    );
    assert_eq!(
        action(&["pull", "--ff-only", "origin", "main"]),
        Some(ToolbarAction::Pull)
    );
    assert_eq!(
        action(&["fetch", "origin", "main:main"]),
        Some(ToolbarAction::Fetch)
    );
    assert_eq!(action(&["stash", "push", "-u"]), Some(ToolbarAction::Stash));
    assert_eq!(action(&["stash", "pop"]), Some(ToolbarAction::Pop));
    assert_eq!(action(&["stash", "drop"]), None);
    assert_eq!(action(&["rebase", "origin/main"]), None);
    assert_eq!(action(&[]), None);
}
