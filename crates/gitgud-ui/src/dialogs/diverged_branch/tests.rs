use super::*;

#[test]
fn merges_between_stashing_and_popping_the_changes() {
    assert_eq!(
        reconcile_steps("feature", "origin/feature", Reconcile::Merge, true),
        [
            vec!["stash", "push", "-u"],
            vec!["checkout", "feature"],
            vec!["merge", "origin/feature"],
            vec!["stash", "pop"],
        ]
    );
}

#[test]
fn resets_leaving_the_changes_stashed() {
    assert_eq!(
        reconcile_steps("feature", "origin/feature", Reconcile::Reset, true),
        [
            vec!["stash", "push", "-u"],
            vec!["checkout", "feature"],
            vec!["reset", "--hard", "origin/feature"],
        ]
    );
    assert_eq!(
        reconcile_steps("feature", "origin/feature", Reconcile::Reset, false).len(),
        2
    );
}
