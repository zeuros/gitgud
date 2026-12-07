use super::*;
use crate::status::test_repo::{TestRepo, git_in, try_git_in};

fn git_dir_with(names: &[&str]) -> tempfile::TempDir {
    let git_dir = tempfile::tempdir().unwrap();
    for name in names {
        let path = git_dir.path().join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "").unwrap();
    }
    git_dir
}

fn detect(names: &[&str]) -> Option<GitOperation> {
    detect_operation_in_progress(git_dir_with(names).path())
}

#[test]
fn is_none_when_no_operation_stopped() {
    assert_eq!(detect(&[]), None);
}

#[test]
fn tells_each_operation_from_its_state_file() {
    assert_eq!(detect(&["rebase-merge"]), Some(GitOperation::Rebase));
    assert_eq!(
        detect(&["rebase-apply/rebasing"]),
        Some(GitOperation::Rebase)
    );
    assert_eq!(
        detect(&["CHERRY_PICK_HEAD"]),
        Some(GitOperation::CherryPick)
    );
    assert_eq!(detect(&["REVERT_HEAD"]), Some(GitOperation::Revert));
    assert_eq!(detect(&["MERGE_HEAD"]), Some(GitOperation::Merge));
}

#[test]
fn is_a_rebase_when_the_rebase_stopped_on_a_merge() {
    assert_eq!(
        detect(&["rebase-merge/done", "MERGE_HEAD"]),
        Some(GitOperation::Rebase)
    );
}

#[test]
fn ignores_a_stopped_git_am() {
    assert_eq!(detect(&["rebase-apply/applying"]), None);
}

#[test]
fn only_a_merge_cannot_be_skipped() {
    assert!(!GitOperation::Merge.can_skip());
    assert!(GitOperation::Rebase.can_skip());
}

/// `main` and `feature` both change `a`.
fn conflicting_branches() -> TestRepo {
    let repo = TestRepo::new();
    repo.run(&["checkout", "-q", "-b", "feature"]);
    repo.commit("a", "theirs", "theirs");
    repo.run(&["checkout", "-q", "main"]);
    repo.commit("a", "ours", "ours");
    repo
}

#[test]
fn detects_real_operations() {
    let repo = conflicting_branches();
    assert_eq!(operation_in_progress(&repo.git()).unwrap(), None);

    let operations = [
        (
            vec!["merge", "feature"],
            vec!["merge", "--abort"],
            GitOperation::Merge,
        ),
        (
            vec!["rebase", "feature"],
            vec!["rebase", "--abort"],
            GitOperation::Rebase,
        ),
        (
            vec!["cherry-pick", "feature"],
            vec!["cherry-pick", "--abort"],
            GitOperation::CherryPick,
        ),
    ];
    for (start, abort, expected) in operations {
        assert!(!try_git_in(&repo.path, &start, &[]).status.success());
        assert_eq!(operation_in_progress(&repo.git()).unwrap(), Some(expected));
        repo.run(&abort);
    }
}

#[test]
fn reads_a_linked_worktree_state_from_its_own_git_dir() {
    let repo = conflicting_branches();
    let linked_worktree_path = repo.root.path().join("linked");
    repo.run(&[
        "worktree",
        "add",
        "-q",
        "-b",
        "linked",
        linked_worktree_path.to_str().unwrap(),
        "main",
    ]);

    assert!(
        !try_git_in(&linked_worktree_path, &["merge", "feature"], &[])
            .status
            .success()
    );

    let linked = Git::new(&linked_worktree_path);
    assert_eq!(
        operation_in_progress(&linked).unwrap(),
        Some(GitOperation::Merge)
    );
    assert_eq!(operation_in_progress(&repo.git()).unwrap(), None);
    let git_dir = linked.git_dirs().unwrap().git_dir;
    assert!(git_dir.ends_with("worktrees/linked"), "{git_dir:?}");
    git_in(&linked_worktree_path, &["merge", "--abort"]);
}
