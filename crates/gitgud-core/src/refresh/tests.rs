use std::time::{Duration, Instant};

use super::load::tag_remote_name;
use super::watch::{changed_since, is_index};
use super::*;
use crate::repos::FoundRepository;
use gitgud_git::test_repo::{TestRepo, git_in};

fn opened(path: &Path) -> (Refresher, Repos) {
    let mut refresher = Refresher::new(|| {});
    let mut repos = Repos::default();
    let found = FoundRepository {
        main_worktree_path: path.to_path_buf(),
        worktree_path: path.to_path_buf(),
    };
    refresher.apply(&mut repos, Action::OpenRepo(found));
    (refresher, repos)
}

/// Receives until `done` holds.
fn receive_until(refresher: &mut Refresher, repos: &mut Repos, done: impl Fn(&Repos) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(repos) {
        assert!(Instant::now() < deadline, "timed out");
        std::thread::sleep(Duration::from_millis(20));
        refresher.receive(repos);
    }
}

#[test]
fn refreshing_all_loads_the_log_refs_and_status() {
    let TestRepo { root: _root, path } = TestRepo::new();
    std::fs::write(path.join("b"), "b").unwrap();
    git_in(&path, &["stash", "-u", "-q"]);
    std::fs::write(path.join("c"), "c").unwrap();
    let (mut refresher, mut repos) = opened(&path);

    receive_until(&mut refresher, &mut repos, logs_loaded);
    while refresher.is_refreshing() {
        std::thread::sleep(Duration::from_millis(20));
        refresher.receive(&mut repos);
    }

    let data = repos.current().unwrap().data();
    let summaries: Vec<&str> = data
        .logs
        .iter()
        .map(|commit| commit.summary.as_str())
        .collect();
    assert!(summaries.contains(&"add a"), "{summaries:?}");
    assert_eq!(data.stashes.len(), 1);
    assert!(
        !data
            .logs
            .iter()
            .any(|commit| commit.sha == data.stashes[0].sha),
        "the stash shows as its index commit"
    );
    assert_eq!(data.branches.len(), 1);
    assert_eq!(data.worktrees.len(), 1);
    assert_eq!(data.work_dir_status.unstaged.len(), 1);
    assert_eq!(data.operation_in_progress, None);
    assert_eq!(repos.current().unwrap().head_branch().unwrap().name, "main");
}

fn logs_loaded(repos: &Repos) -> bool {
    repos
        .current()
        .is_some_and(|repo| !repo.data().logs.is_empty())
}

#[test]
fn an_older_status_load_is_dropped() {
    let TestRepo { root: _root, path } = TestRepo::new();
    let (mut refresher, mut repos) = opened(&path);
    let repo_id = repos.current().unwrap().id.clone();
    let stale_generation = refresher.generations[&(repo_id.clone(), Query::Status)];
    refresher.refresh(&mut repos, Refresh::Status);

    let stale_status = WorkDirStatus {
        unstaged: vec![gitgud_git::status::WorkingDirectoryFileChange {
            path: "stale".into(),
            kind: gitgud_git::status::FileStatusKind::New,
            old_path: None,
            staged: false,
            unmerged: None,
        }],
        ..WorkDirStatus::default()
    };
    refresher.loads_running += 1;
    refresher
        .sender
        .send(Message::Loaded {
            repo_id,
            query: Query::Status,
            generation: stale_generation,
            update: Ok(Update::Status {
                work_dir_status: stale_status,
                operation_in_progress: None,
            }),
        })
        .unwrap();
    refresher.receive(&mut repos);

    assert!(
        repos
            .current()
            .unwrap()
            .data()
            .work_dir_status
            .unstaged
            .is_empty()
    );
}

#[test]
fn a_result_goes_to_the_repo_it_was_loaded_for() {
    let TestRepo { root: _root, path } = TestRepo::new();
    let TestRepo {
        root: _other_root,
        path: other_path,
    } = TestRepo::new();
    let (mut refresher, mut repos) = opened(&path);
    repos.apply(Action::OpenRepo(FoundRepository {
        main_worktree_path: other_path.clone(),
        worktree_path: other_path.clone(),
    }));

    receive_until(&mut refresher, &mut repos, |repos| {
        repos
            .repo(&path)
            .is_some_and(|repo| !repo.data().logs.is_empty())
    });

    assert!(repos.repo(&other_path).unwrap().data().logs.is_empty());
}

#[test]
fn a_file_written_refreshes_the_status() {
    let TestRepo { root: _root, path } = TestRepo::new();
    let (mut refresher, mut repos) = opened(&path);
    receive_until(&mut refresher, &mut repos, logs_loaded);
    refresher.receive(&mut repos);
    // The watch starts on its own thread.
    std::thread::sleep(Duration::from_millis(500));

    std::fs::write(path.join("new"), "new").unwrap();

    receive_until(&mut refresher, &mut repos, |repos| {
        !repos
            .current()
            .unwrap()
            .data()
            .work_dir_status
            .unstaged
            .is_empty()
    });
}

#[test]
fn a_commit_made_elsewhere_reloads_the_log() {
    let TestRepo { root: _root, path } = TestRepo::new();
    let (mut refresher, mut repos) = opened(&path);
    receive_until(&mut refresher, &mut repos, logs_loaded);
    refresher.receive(&mut repos);
    std::thread::sleep(Duration::from_millis(500));

    git_in(
        &path,
        &["commit", "-q", "--allow-empty", "-m", "made elsewhere"],
    );

    receive_until(&mut refresher, &mut repos, |repos| {
        let logs = &repos.current().unwrap().data().logs;
        logs.iter().any(|commit| commit.summary == "made elsewhere")
    });
}

// Windows keeps the folder while the watcher and the shells have it open.
#[cfg(unix)]
#[test]
fn a_removed_repo_folder_closes_its_tab_on_refresh() {
    let TestRepo { root, path } = TestRepo::new();
    let (mut refresher, mut repos) = opened(&path);
    drop(root);

    refresher.refresh(&mut repos, Refresh::All);

    assert!(repos.current().is_none());
    assert_eq!(refresher.take_notices(), [Notice::RepoRemoved(path)]);
}

#[test]
fn index_paths_only_refresh_the_status() {
    assert!(is_index("/repo/.git/index"));
    assert!(is_index("/repo/.git/worktrees/feature/index"));
    assert!(!is_index("/repo/.git/refs/heads/index"));
}

#[test]
fn deleted_or_newer_paths_changed_since_the_log_loaded() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("main");
    std::fs::write(&file, "sha").unwrap();
    let file = file.to_str().unwrap().to_string();

    assert!(changed_since(
        std::slice::from_ref(&file),
        SystemTime::UNIX_EPOCH
    ));
    assert!(!changed_since(
        std::slice::from_ref(&file),
        SystemTime::now() + Duration::from_secs(60)
    ));
    assert!(changed_since(&["/deleted/ref".into()], SystemTime::now()));
}

#[test]
fn remote_tags_come_from_origin_else_the_first_remote() {
    let remote = |name: &str| Remote {
        name: name.into(),
        url: String::new(),
    };

    assert_eq!(
        tag_remote_name(&[remote("fork"), remote("origin")]).as_deref(),
        Some("origin")
    );
    assert_eq!(tag_remote_name(&[remote("fork")]).as_deref(), Some("fork"));
    assert_eq!(tag_remote_name(&[]), None);
}

#[test]
fn a_stash_older_than_the_commit_limit_still_shows_as_its_index_commit() {
    let TestRepo { root: _root, path } = TestRepo::new();
    std::fs::write(path.join("a"), "changed").unwrap();
    git_in(&path, &["stash", "-q"]);
    for index in 0..3 {
        std::fs::write(path.join(format!("later{index}")), "x").unwrap();
        git_in(&path, &["add", "."]);
        git_in(&path, &["commit", "-q", "-m", &format!("later {index}")]);
    }
    let git = Git::new(&path);
    let stashes = gitgud_git::stash::stashes(&git).unwrap();

    let logs = load::load_log(&git, &stashes, &[], 1).unwrap();

    let index_sha = stashes[0].index_sha().unwrap();
    assert!(logs.iter().any(|commit| commit.sha == index_sha));
    assert!(!logs.iter().any(|commit| commit.sha == stashes[0].sha));
}

#[test]
fn a_stash_with_untracked_files_shows_as_its_index_commit_alone() {
    let TestRepo { root: _root, path } = TestRepo::new();
    std::fs::write(path.join("a"), "changed").unwrap();
    std::fs::write(path.join("new"), "untracked").unwrap();
    git_in(&path, &["stash", "-q", "-u"]);
    let git = Git::new(&path);
    let stashes = gitgud_git::stash::stashes(&git).unwrap();

    let logs = load::load_log(&git, &stashes, &[], 100).unwrap();

    let untracked_sha = stashes[0].untracked_sha().unwrap();
    assert!(!logs.iter().any(|commit| commit.sha == untracked_sha));
    let index_sha = stashes[0].index_sha().unwrap();
    assert!(logs.iter().any(|commit| commit.sha == index_sha));
}

#[test]
fn extending_the_log_loads_older_commits_and_keeps_them() {
    let TestRepo { root: _root, path } = TestRepo::new();
    for index in 1..=4 {
        let date = format!("@{} +0000", 1_700_000_000 + index * 100);
        let output = gitgud_git::test_repo::try_git_in(
            &path,
            &["commit", "-q", "--allow-empty", "-m", &format!("c{index}")],
            &[("GIT_COMMITTER_DATE", &date)],
        );
        assert!(output.status.success());
    }
    let (mut refresher, mut repos) = opened(&path);
    receive_until(&mut refresher, &mut repos, logs_loaded);
    refresher.set_log_commit_count(1);
    refresher.refresh(&mut repos, Refresh::LogsAndBranches);
    let log_length =
        |length: usize| move |repos: &Repos| repos.current().unwrap().data().logs.len() == length;
    receive_until(&mut refresher, &mut repos, log_length(1));

    refresher.extend_log_to(&mut repos, 1_700_000_200);
    receive_until(&mut refresher, &mut repos, log_length(5));

    refresher.refresh(&mut repos, Refresh::LogsAndBranches);
    while refresher.is_refreshing() {
        std::thread::sleep(Duration::from_millis(20));
        refresher.receive(&mut repos);
    }
    assert_eq!(repos.current().unwrap().data().logs.len(), 5);
}
