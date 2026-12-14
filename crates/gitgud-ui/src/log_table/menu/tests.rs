use super::*;
use gitgud_git::branch::{Branch, BranchType};
use gitgud_git::commit::Commit;

fn commit(sha: &str, parent_shas: &[&str]) -> Commit {
    Commit {
        sha: sha.into(),
        parent_shas: parent_shas.iter().map(|sha| sha.to_string()).collect(),
        ..Commit::default()
    }
}

/// main: c → b → a; side: d → a.
fn repo(selection: &[&str]) -> Repo {
    let mut repo = Repo::new("/repo");
    repo.update_data(|data| {
        data.logs = vec![
            commit("d", &["a"]),
            commit("c", &["b"]),
            commit("b", &["a"]),
            commit("a", &[]),
        ];
        data.branches = vec![Branch {
            name: "main".into(),
            upstream: None,
            push_target: None,
            tip_sha: "c".into(),
            branch_type: BranchType::Local,
            ref_name: "refs/heads/main".into(),
            is_head_pointed: true,
        }];
    });
    repo.selected_commit_shas = selection.iter().map(|sha| sha.to_string()).collect();
    repo
}

#[test]
fn squashes_a_commit_into_its_parent_on_head_history() {
    let repo = repo(&["c"]);
    assert_eq!(squash_chain(&repo, "c"), Some(vec!["c".into(), "b".into()]));
    assert_eq!(squash_chain(&repo, "d"), None);
    assert_eq!(squash_chain(&repo, "a"), None);
}

#[test]
fn squashes_the_selection_when_right_clicked_inside_it() {
    let repo = repo(&["b", "c"]);
    assert_eq!(squash_chain(&repo, "b"), Some(vec!["c".into(), "b".into()]));
    let not_a_chain = self::repo(&["c", "a"]);
    assert_eq!(squash_chain(&not_a_chain, "c"), None);
}

#[test]
fn tells_head_history() {
    let repo = repo(&[]);
    assert!(is_on_head_history(&repo, "c"));
    assert!(is_on_head_history(&repo, "a"));
    assert!(!is_on_head_history(&repo, "d"));
}

#[test]
fn links_to_a_commit_per_host() {
    assert_eq!(
        commit_web_url("https://github.com/me/app", "abc"),
        "https://github.com/me/app/commit/abc"
    );
    assert_eq!(
        commit_web_url("https://gitlab.com/me/app", "abc"),
        "https://gitlab.com/me/app/-/commit/abc"
    );
    assert_eq!(
        commit_web_url("https://bitbucket.org/me/app", "abc"),
        "https://bitbucket.org/me/app/commits/abc"
    );
}
