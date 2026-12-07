use std::process::Command;
use std::time::{Duration, Instant};

use super::load::tag_remote_name;
use super::watch::{changed_since, is_index};
use super::*;
use crate::repos::FoundRepository;

fn git_in(dir: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// A repository on `main` with one commit.
fn test_repo() -> (tempfile::TempDir, PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("repo");
    git_in(root.path(), &["init", "-q", "-b", "main", "repo"]);
    std::fs::write(path.join("a"), "a").unwrap();
    git_in(&path, &["add", "a"]);
    git_in(&path, &["commit", "-q", "-m", "add a"]);
    (root, path)
}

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
    let (_root, path) = test_repo();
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
    let (_root, path) = test_repo();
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
    let (_root, path) = test_repo();
    let (_other_root, other_path) = test_repo();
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
    let (_root, path) = test_repo();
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
    let (_root, path) = test_repo();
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

#[test]
fn a_removed_repo_folder_closes_its_tab_on_refresh() {
    let (root, path) = test_repo();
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
