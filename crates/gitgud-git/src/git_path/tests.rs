use super::*;

fn worktree() -> GitDirs {
    GitDirs {
        git_dir: "/repo/.git/worktrees/wt".into(),
        common_dir: "/repo/.git".into(),
    }
}

#[test]
fn keeps_the_per_worktree_state_in_the_worktree_git_dir() {
    for name in ["index.lock", "rebase-merge", "FETCH_HEAD", "MERGE_HEAD"] {
        assert_eq!(
            git_path(&worktree(), name),
            Path::new("/repo/.git/worktrees/wt").join(name)
        );
    }
    assert_eq!(
        git_path(&worktree(), "refs/bisect/bad"),
        Path::new("/repo/.git/worktrees/wt/refs/bisect/bad")
    );
}

#[test]
fn shares_refs_with_the_main_repository() {
    assert_eq!(
        git_path(&worktree(), "refs/stash"),
        Path::new("/repo/.git/refs/stash")
    );
    assert_eq!(
        git_path(&worktree(), "packed-refs"),
        Path::new("/repo/.git/packed-refs")
    );
}

#[test]
fn amend_from_file_quotes_the_path_for_the_shell() {
    assert_eq!(
        amend_from_file(Path::new("/my repo/it's")),
        r"exec git commit --amend -F '/my repo/it'\''s' && rm '/my repo/it'\''s'"
    );
}
