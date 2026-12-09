use super::*;

#[test]
fn creates_a_repository_in_the_folder() {
    let folder = tempfile::tempdir().unwrap();
    let found = init_repository(folder.path()).unwrap();
    assert!(folder.path().join(".git").is_dir());
    assert_eq!(found.worktree_path, folder.path());
}
