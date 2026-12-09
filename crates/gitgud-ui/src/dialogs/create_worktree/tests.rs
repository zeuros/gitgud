use super::*;

#[test]
fn the_worktree_goes_beside_the_main_worktree() {
    assert_eq!(
        default_worktree_path("/home/me/app", "feature/login"),
        "/home/me/app.worktrees/feature/login"
    );
}

#[test]
fn an_existing_branch_is_checked_out_a_new_one_created() {
    assert_eq!(
        worktree_add_args("/w", "main", "origin/main", true),
        ["worktree", "add", "/w", "main"]
    );
    assert_eq!(
        worktree_add_args("/w", "login", "origin/login", false),
        ["worktree", "add", "-b", "login", "/w", "origin/login"]
    );
}
