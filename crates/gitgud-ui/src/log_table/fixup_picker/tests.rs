use gitgud_git::branch::{Branch, BranchType};

use super::*;

fn commit(sha: &str, parent_shas: &[&str]) -> Commit {
    Commit {
        sha: sha.into(),
        parent_shas: parent_shas.iter().map(|sha| sha.to_string()).collect(),
        ..Commit::default()
    }
}

/// main: m merges d into b → a; side: d → a.
fn repo() -> Repo {
    let mut repo = Repo::new("/repo");
    repo.update_data(|data| {
        data.logs = vec![
            commit("m", &["b", "d"]),
            commit("d", &["a"]),
            commit("b", &["a"]),
            commit("a", &[]),
        ];
        data.branches = vec![Branch {
            name: "main".into(),
            upstream: None,
            push_target: None,
            tip_sha: "m".into(),
            branch_type: BranchType::Local,
            ref_name: "refs/heads/main".into(),
            is_head_pointed: true,
        }];
    });
    repo
}

#[test]
fn a_commit_on_head_history_takes_a_fixup() {
    let repo = repo();
    assert!(is_fixup_target(&repo, &commit("b", &["a"])));
    assert!(is_fixup_target(&repo, &commit("a", &[])));
}

#[test]
fn a_merge_takes_no_fixup() {
    assert!(!is_fixup_target(&repo(), &commit("m", &["b", "d"])));
}

#[test]
fn a_commit_off_head_history_takes_no_fixup() {
    let mut repo = repo();
    repo.update_data(|data| data.branches[0].tip_sha = "b".into());
    assert!(!is_fixup_target(&repo, &commit("d", &["a"])));
}
