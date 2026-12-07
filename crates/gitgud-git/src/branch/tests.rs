use super::*;

/// A repo with one commit on `main`, git configured to commit without the user's config.
pub(crate) fn test_repo() -> (tempfile::TempDir, Git) {
    let dir = tempfile::tempdir().unwrap();
    let git = Git::new(dir.path());
    git.run(&["init", "-q", "-b", "main"]).unwrap();
    commit(&git, "first");
    (dir, git)
}

pub(crate) fn commit(git: &Git, message: &str) {
    git.run(&[
        "-c",
        "user.name=Test",
        "-c",
        "user.email=test@example.com",
        "-c",
        "commit.gpgsign=false",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        message,
    ])
    .unwrap();
}

fn local_branch(name: &str, upstream: Option<&str>, is_head_pointed: bool) -> Branch {
    Branch {
        name: name.into(),
        upstream: upstream.map(Into::into),
        tip_sha: "abc".into(),
        branch_type: BranchType::Local,
        ref_name: format!("refs/heads/{name}"),
        is_head_pointed,
    }
}

fn remote_branch(name: &str) -> Branch {
    Branch {
        name: name.into(),
        upstream: None,
        tip_sha: "abc".into(),
        branch_type: BranchType::Remote,
        ref_name: format!("refs/remotes/{name}"),
        is_head_pointed: false,
    }
}

fn names(branches: &[Branch]) -> Vec<(Option<&str>, Option<&str>)> {
    to_local_and_remote_pairs(branches)
        .into_iter()
        .map(|pair| {
            (
                pair.local_branch.map(|branch| branch.name.as_str()),
                pair.remote_branch.map(|branch| branch.name.as_str()),
            )
        })
        .collect()
}

#[test]
fn pairs_a_local_branch_with_its_upstream_on_any_remote() {
    let branches = [
        local_branch("feature", Some("fork/feature"), false),
        remote_branch("fork/feature"),
    ];
    assert_eq!(names(&branches), [(Some("feature"), Some("fork/feature"))]);
}

#[test]
fn pairs_a_local_branch_without_upstream_with_the_same_name_on_origin() {
    let branches = [
        remote_branch("origin/main"),
        local_branch("main", None, false),
    ];
    assert_eq!(names(&branches), [(Some("main"), Some("origin/main"))]);
}

#[test]
fn prefers_the_upstream_the_other_remote_branch_keeping_its_own_chip() {
    let branches = [
        remote_branch("origin/feature"),
        remote_branch("fork/feature"),
        local_branch("feature", Some("fork/feature"), false),
    ];
    assert_eq!(
        names(&branches),
        [
            (Some("feature"), Some("fork/feature")),
            (None, Some("origin/feature"))
        ]
    );
}

#[test]
fn leaves_a_same_named_remote_branch_its_own_chip_when_the_upstream_points_elsewhere() {
    let branches = [
        local_branch("feature", Some("upstream/new-pr"), false),
        remote_branch("fork/feature"),
    ];
    assert_eq!(
        names(&branches),
        [(Some("feature"), None), (None, Some("fork/feature"))]
    );
}

#[test]
fn pairs_a_local_branch_without_upstream_with_the_same_name_on_another_remote() {
    let branches = [
        local_branch("feature", None, false),
        remote_branch("fork/feature"),
    ];
    assert_eq!(names(&branches), [(Some("feature"), Some("fork/feature"))]);
}

#[test]
fn puts_the_head_pointed_pair_first() {
    let branches = [
        local_branch("a", None, false),
        local_branch("b", None, true),
    ];
    assert_eq!(names(&branches), [(Some("b"), None), (Some("a"), None)]);
}

fn remote_names(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| name.to_string()).collect()
}

#[test]
fn default_upstream_remote_picks_the_remote_already_holding_the_branch() {
    let remotes = remote_names(&["fork", "origin"]);
    let remote_branches = [remote_branch("origin/feature")];
    assert_eq!(
        default_upstream_remote(&remotes, "feature", &remote_branches),
        Some("origin")
    );
}

#[test]
fn default_upstream_remote_else_origin_not_the_first_remote() {
    let remotes = remote_names(&["fork", "origin"]);
    assert_eq!(
        default_upstream_remote(&remotes, "feature", &[]),
        Some("origin")
    );
}

#[test]
fn default_upstream_remote_else_the_first_remote() {
    let remotes = remote_names(&["fork", "upstream"]);
    assert_eq!(
        default_upstream_remote(&remotes, "feature", &[]),
        Some("fork")
    );
}

#[test]
fn upstream_and_local_branch_lookups() {
    let feature = local_branch("feature", Some("fork/feature"), false);
    let main = local_branch("main", None, false);
    assert_eq!(upstream_of(&feature), "fork/feature");
    assert_eq!(upstream_of(&main), "origin/main");
    assert_eq!(remote_ref_of(&remote_branch("fork/x")), "fork/x");

    let branches = [feature.clone(), main.clone()];
    assert_eq!(
        local_branch_of(&remote_branch("fork/feature"), &branches),
        Some(&feature)
    );
    assert_eq!(
        local_branch_of(&remote_branch("fork/main"), &branches),
        Some(&main)
    );
    assert_eq!(normalized_branch_name("origin/main"), "main");
    assert_eq!(
        parse_remote("origin/feature/x"),
        RemoteAndBranch {
            remote: "origin".into(),
            branch: "feature/x".into()
        }
    );
}

#[test]
fn parses_for_each_ref_and_marks_the_branch_origin_head_points_to() {
    let output = "refs/heads/main\0main\0origin/main\0aaa\0\0*\n\
                  refs/remotes/origin/HEAD\0origin\0\0bbb\0refs/remotes/origin/main\0 \n\
                  refs/remotes/origin/main\0origin/main\0\0bbb\0\0 \n";
    let branches = parse_branches(output).unwrap();
    assert_eq!(branches.len(), 2);
    assert_eq!(branches[0], {
        let mut main = local_branch("main", Some("origin/main"), true);
        main.tip_sha = "aaa".into();
        main
    });
    assert!(branches[1].is_remote() && branches[1].is_head_pointed);
}

#[test]
fn reads_branches_and_detached_head_from_git() {
    let (_dir, git) = test_repo();
    git.run(&["branch", "feature"]).unwrap();
    let branches = branches(&git).unwrap();
    let names: Vec<_> = branches
        .iter()
        .map(|branch| (branch.name.as_str(), branch.is_head_pointed))
        .collect();
    assert_eq!(names, [("feature", false), ("main", true)]);
    assert_eq!(detached_head_sha(&git).unwrap(), None);

    git.run(&["checkout", "-q", "--detach"]).unwrap();
    assert_eq!(
        detached_head_sha(&git).unwrap().as_deref(),
        Some(branches[1].tip_sha.as_str())
    );
}
