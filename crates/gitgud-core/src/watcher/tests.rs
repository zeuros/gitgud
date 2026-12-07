use super::*;

#[test]
fn git_ignore_rules_skip_ignored_dirs_and_files() {
    let worktree = tempfile::tempdir().unwrap();
    let worktree = worktree.path();
    for dir in [".git/info", ".venv/lib", "src/generated", "src/kept"] {
        std::fs::create_dir_all(worktree.join(dir)).unwrap();
    }
    std::fs::write(worktree.join(".gitignore"), ".venv/\n*.log\n").unwrap();
    std::fs::write(worktree.join("src/.gitignore"), "generated/\n!keep.log\n").unwrap();
    std::fs::write(worktree.join(".git/info/exclude"), "local.txt\n").unwrap();

    let dirs = tree_dirs(worktree, true, &[".git".into()], true);
    let rules = GitIgnoreRules::read(worktree, &dirs);
    let relative_dirs: Vec<_> = dirs
        .iter()
        .map(|dir| dir.strip_prefix(worktree).unwrap().to_path_buf())
        .collect();

    assert_eq!(relative_dirs.len(), 2, "{relative_dirs:?}");
    assert!(
        relative_dirs.contains(&PathBuf::from("src"))
            && relative_dirs.contains(&PathBuf::from("src/kept"))
    );
    assert!(rules.is_ignored(Path::new(".venv/lib/site.py"), false));
    assert!(rules.is_ignored(Path::new("src/generated/a.ts"), false));
    assert!(rules.is_ignored(Path::new("build.log"), false));
    assert!(rules.is_ignored(Path::new("local.txt"), false));
    assert!(!rules.is_ignored(Path::new("src/keep.log"), false));
    assert!(!rules.is_ignored(Path::new("src/kept/a.ts"), false));
}

#[test]
fn anchored_ignored_dirs_match_only_below_the_root() {
    let common_dir = tempfile::tempdir().unwrap();
    let common_dir = common_dir.path();
    for dir in ["objects/ab", "refs/heads/hooks", "hooks"] {
        std::fs::create_dir_all(common_dir.join(dir)).unwrap();
    }
    let ignored_dirs = ["/objects".to_string(), "/hooks".to_string()];

    let dirs = tree_dirs(common_dir, true, &ignored_dirs, false);
    let roots = [Root {
        path: common_dir.to_path_buf(),
        git_ignore_rules: None,
    }];

    assert_eq!(dirs.len(), 3, "{dirs:?}");
    assert!(dirs.contains(&common_dir.join("refs/heads/hooks")));
    assert!(is_ignored(
        &common_dir.join("objects/ab/cd"),
        false,
        &roots,
        &ignored_dirs
    ));
    assert!(!is_ignored(
        &common_dir.join("refs/heads/hooks/main"),
        false,
        &roots,
        &ignored_dirs
    ));
    assert!(!is_ignored(
        &common_dir.join("refs/heads/objects"),
        false,
        &roots,
        &ignored_dirs
    ));
}

#[test]
fn the_watch_limit_message_names_the_limit_and_how_to_raise_it() {
    let error = WatchError::WatchLimit {
        max_user_watches: Some(8192),
    };

    let message = error.user_message(Path::new("/home/me/big-repo"));

    assert!(
        message.contains("Can't watch every folder of big-repo"),
        "{message}"
    );
    assert!(
        message.contains("fs.inotify.max_user_watches = 8192"),
        "{message}"
    );
    assert!(
        message.contains("sudo sysctl fs.inotify.max_user_watches=524288"),
        "{message}"
    );
}

#[test]
fn another_failure_gives_its_error() {
    let error = WatchError::Other("No such file or directory".into());

    let message = error.user_message(Path::new("/home/me/repo"));

    assert!(
        message.starts_with("Can't watch the files of repo: No such file or directory. Until then"),
        "{message}"
    );
}

#[test]
fn changes_arrive_in_one_batch() {
    let root = tempfile::tempdir().unwrap();
    std::fs::create_dir(root.path().join("node_modules")).unwrap();
    let options = WatchOptions {
        ignored_dirs: vec!["node_modules".into()],
        respect_git_ignore: false,
    };
    let (sender, receiver) = std::sync::mpsc::channel();
    let _watch = watch(root.path(), &options, move |event| {
        let _ = sender.send(event);
    })
    .unwrap();

    std::fs::write(root.path().join("a.txt"), "a").unwrap();
    std::fs::write(root.path().join("node_modules/b.js"), "b").unwrap();
    std::fs::create_dir(root.path().join("new")).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    std::fs::write(root.path().join("new/c.txt"), "c").unwrap();

    let WatchEvent::Changed(paths) = receiver.recv_timeout(Duration::from_secs(5)).unwrap() else {
        panic!("expected a batch");
    };
    let file_names: HashSet<&str> = paths
        .iter()
        .filter_map(|path| path.rsplit('/').next())
        .collect();
    assert!(file_names.contains("a.txt"), "{paths:?}");
    assert!(file_names.contains("c.txt"), "{paths:?}");
    assert!(!file_names.contains("b.js"), "{paths:?}");
}
