use super::*;
use crate::test_repo::TestRepo;

fn worktree(path: &str, branch_name: Option<&str>, is_main: bool) -> Worktree {
    Worktree {
        path: path.into(),
        head_sha: "abc".into(),
        branch_name: branch_name.map(Into::into),
        is_detached: branch_name.is_none(),
        is_main,
        is_locked: false,
        lock_reason: None,
    }
}

fn sample_worktrees() -> Vec<Worktree> {
    vec![
        worktree("/repo", Some("main"), true),
        worktree("/repo-feature", Some("feature"), false),
        worktree("/repo-detached", None, false),
    ]
}

#[test]
fn without_trailing_slash_drops_the_trailing_separators_but_keeps_a_root() {
    assert_eq!(without_trailing_slash("/repo//"), "/repo");
    assert_eq!(without_trailing_slash("C:\\repo\\"), "C:\\repo");
    assert_eq!(without_trailing_slash("/"), "/");
}

#[test]
fn main_worktree_of_a_linked_worktree() {
    assert_eq!(
        main_worktree_of("/repo/.git", "/repo-feature"),
        Some("/repo")
    );
}

#[test]
fn main_worktree_of_the_main_worktree_or_a_bare_repository_is_none() {
    assert_eq!(main_worktree_of("/repo/.git", "/repo"), None);
    assert_eq!(main_worktree_of("/bare.git", "/x"), None);
}

#[test]
fn branches_checked_out_elsewhere_lists_the_branches_of_the_other_worktrees() {
    let worktrees = sample_worktrees();
    assert_eq!(
        branches_checked_out_elsewhere(&worktrees, Some("/repo-feature")),
        HashMap::from([("main".into(), "/repo".into())])
    );
    assert_eq!(
        branches_checked_out_elsewhere(&worktrees, Some("/repo")),
        HashMap::from([("feature".into(), "/repo-feature".into())])
    );
}

#[test]
fn worktree_name_is_the_folder_name() {
    assert_eq!(
        worktree_name("/home/me/gitgud-disjoint-trees/"),
        "gitgud-disjoint-trees"
    );
}

#[test]
fn parses_porcelain_blocks() {
    let output = "worktree /repo\nHEAD aaa\nbranch refs/heads/main\n\n\
                  worktree /repo-x/\nHEAD bbb\ndetached\nlocked\n\n\
                  worktree /repo-y\nHEAD ccc\nbranch refs/heads/feature/y\nlocked on a usb stick\n";
    assert_eq!(
        parse_worktrees(output),
        [
            Worktree {
                head_sha: "aaa".into(),
                ..worktree("/repo", Some("main"), true)
            },
            Worktree {
                head_sha: "bbb".into(),
                is_locked: true,
                ..worktree("/repo-x", None, false)
            },
            Worktree {
                head_sha: "ccc".into(),
                is_locked: true,
                lock_reason: Some("on a usb stick".into()),
                ..worktree("/repo-y", Some("feature/y"), false)
            },
        ]
    );
}

#[test]
fn reads_worktrees_from_git() {
    let repo = TestRepo::new();
    let git = repo.git();
    let linked_path = repo.root.path().join("linked");
    git.run(&[
        "worktree",
        "add",
        "-q",
        "-b",
        "feature",
        linked_path.to_str().unwrap(),
    ])
    .unwrap();

    let worktrees = worktrees(&git).unwrap();
    assert_eq!(worktrees.len(), 2);
    assert!(worktrees[0].is_main);
    assert_eq!(worktrees[0].branch_name.as_deref(), Some("main"));
    assert_eq!(worktrees[1].branch_name.as_deref(), Some("feature"));
    assert_eq!(worktree_name(&worktrees[1].path), "linked");
    assert_eq!(worktrees[0].head_sha, worktrees[1].head_sha);
}
