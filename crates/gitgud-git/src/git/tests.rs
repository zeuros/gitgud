use super::*;

fn temp_repo(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gitgud-git-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    Git::new(&dir).run(&["init", "-q"]).unwrap();
    dir
}

#[test]
fn finds_the_subcommand_after_options() {
    assert_eq!(subcommand(&["-c", "core.pager=", "log"]), Some("log"));
    assert_eq!(
        subcommand(&["-C", "/repo", "--no-pager", "commit"]),
        Some("commit")
    );
    assert_eq!(subcommand(&["--version"]), Some("--version"));
    assert!(!needs_lock(&["-c", "a=b", "status"]));
    assert!(needs_lock(&["commit", "-m", "log"]));
    assert!(needs_lock(&[]));
}

#[test]
fn runs_git_and_reports_its_errors() {
    let dir = temp_repo("run");
    let git = Git::new(&dir);
    assert_eq!(
        git.run(&["rev-parse", "--is-inside-work-tree"]).unwrap(),
        "true\n"
    );
    let Err(Error::Git { status, stderr, .. }) = git.run(&["rev-parse", "HEAD"]) else {
        panic!("expected a git error");
    };
    assert_eq!(status, Some(128));
    assert!(stderr.contains("HEAD"), "{stderr}");
}

#[test]
fn passes_env_and_input() {
    let dir = temp_repo("env");
    let git = Git::new(&dir);
    let sha = git
        .run_with_input(&["hash-object", "--stdin"], b"text")
        .unwrap();
    assert_eq!(sha.trim().len(), 40);
    let name = git
        .run_with_env(
            &["var", "GIT_AUTHOR_IDENT"],
            &[
                ("GIT_AUTHOR_NAME", "Ada"),
                ("GIT_AUTHOR_EMAIL", "ada@example.com"),
            ],
        )
        .unwrap();
    assert!(name.starts_with("Ada <"), "{name}");
}

#[test]
fn splits_git_dirs_in_a_linked_worktree() {
    let dir = temp_repo("dirs");
    let git = Git::new(&dir);
    let identity = [
        ("GIT_AUTHOR_NAME", "Ada"),
        ("GIT_AUTHOR_EMAIL", "ada@example.com"),
        ("GIT_COMMITTER_NAME", "Ada"),
        ("GIT_COMMITTER_EMAIL", "ada@example.com"),
    ];
    git.run_with_env(&["commit", "-q", "--allow-empty", "-m", "first"], &identity)
        .unwrap();
    let linked = dir.with_file_name(format!(
        "{}-linked",
        dir.file_name().unwrap().to_string_lossy()
    ));
    let _ = std::fs::remove_dir_all(&linked);
    git.run(&["worktree", "add", "-q", &linked.to_string_lossy()])
        .unwrap();

    let linked_dirs = Git::new(&linked).git_dirs().unwrap();
    let main_dirs = git.git_dirs().unwrap();
    assert_eq!(linked_dirs.common_dir, main_dirs.common_dir);
    assert_eq!(main_dirs.git_dir, main_dirs.common_dir);
    assert!(
        linked_dirs
            .git_dir
            .starts_with(main_dirs.common_dir.join("worktrees"))
    );
    let _ = std::fs::remove_dir_all(&linked);
}

#[test]
fn waits_for_index_lock_then_gives_up() {
    let dir = temp_repo("lock");
    let git = Git::new(&dir);
    let lock_path = git.git_path("index.lock").unwrap();
    std::fs::write(&lock_path, "").unwrap();
    assert!(matches!(git.run(&["add", "."]), Err(Error::Locked(_))));
    assert!(git.run(&["status"]).is_ok());

    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(300));
            std::fs::remove_file(&lock_path).unwrap();
        });
        git.run(&["add", "."]).unwrap();
    });
}
