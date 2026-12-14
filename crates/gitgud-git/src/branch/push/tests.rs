use super::*;
use crate::branch::{BranchType, branches};
use crate::test_repo::TestRepo;

fn local_branch(name: &str, upstream: Option<&str>) -> Branch {
    Branch {
        name: name.into(),
        upstream: upstream.map(Into::into),
        push_target: None,
        tip_sha: "abc".into(),
        branch_type: BranchType::Local,
        ref_name: format!("refs/heads/{name}"),
        is_head_pointed: false,
    }
}

#[test]
fn parses_the_default_and_per_branch_push_remotes() {
    let push_remotes =
        parse_push_remotes("remote.pushdefault fork\nbranch.feat/X.pushremote mine\n");
    assert_eq!(push_remotes.default_remote_name.as_deref(), Some("fork"));
    assert_eq!(
        push_remotes
            .remote_name_by_branch_name
            .get("feat/X")
            .map(String::as_str),
        Some("mine")
    );
}

#[test]
fn pushes_to_the_upstream_without_a_push_remote() {
    let branch = local_branch("feat", Some("origin/main"));
    assert_eq!(
        push_target(&branch, &PushRemotes::default()).as_deref(),
        Some("origin/main")
    );
    assert_eq!(
        push_target(&local_branch("feat", None), &PushRemotes::default()),
        None
    );
}

#[test]
fn pushes_to_the_same_name_on_a_push_remote_other_than_the_upstreams() {
    let push_remotes = parse_push_remotes("remote.pushdefault fork\n");
    let branch = local_branch("feat", Some("origin/main"));
    assert_eq!(
        push_target(&branch, &push_remotes).as_deref(),
        Some("fork/feat")
    );
    let without_upstream = local_branch("feat", None);
    assert_eq!(
        push_target(&without_upstream, &push_remotes).as_deref(),
        Some("fork/feat")
    );
}

#[test]
fn keeps_the_upstream_on_the_push_remote_and_prefers_the_branchs_own_push_remote() {
    let push_remotes =
        parse_push_remotes("remote.pushdefault fork\nbranch.feat.pushremote origin\n");
    let branch = local_branch("feat", Some("origin/main"));
    assert_eq!(
        push_target(&branch, &push_remotes).as_deref(),
        Some("origin/main")
    );
}

#[test]
fn branches_carry_the_push_target_git_config_sets() {
    let repo = TestRepo::new();
    let git = repo.git();
    let main_push_target = |git: &Git| {
        branches(git)
            .unwrap()
            .into_iter()
            .find(|branch| branch.name == "main")
            .unwrap()
            .push_target
    };
    assert_eq!(main_push_target(&git), None);
    git.run(&["config", "remote.pushDefault", "fork"]).unwrap();
    assert_eq!(main_push_target(&git).as_deref(), Some("fork/main"));
}
