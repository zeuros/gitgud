use super::*;

#[test]
fn sets_the_upstream_or_pushes_there() {
    assert_eq!(
        upstream_args(false, "feature", "origin", "feature-x"),
        ["branch", "--set-upstream-to=origin/feature-x", "feature"]
    );
    assert_eq!(
        upstream_args(true, "feature", "fork", "feature"),
        ["push", "--set-upstream", "fork", "feature:feature"]
    );
}
