use super::*;
use gitgud_git::branch::BranchType;
use gitgud_git::commit::Commit;

fn commit(sha: &str, parents: &[&str]) -> Commit {
    Commit {
        sha: sha.into(),
        parent_shas: parents.iter().map(|parent| parent.to_string()).collect(),
        ..Commit::default()
    }
}

/// a ← b ← c (main), b ← d (feature)
fn logs() -> Vec<Commit> {
    vec![
        commit("d", &["b"]),
        commit("c", &["b"]),
        commit("b", &["a"]),
        commit("a", &[]),
    ]
}

fn local(name: &str, tip_sha: &str) -> Branch {
    Branch {
        name: name.into(),
        upstream: None,
        push_target: None,
        tip_sha: tip_sha.into(),
        branch_type: BranchType::Local,
        ref_name: format!("refs/heads/{name}"),
        is_head_pointed: false,
    }
}

fn remote(name: &str, tip_sha: &str) -> Branch {
    Branch {
        branch_type: BranchType::Remote,
        ref_name: format!("refs/remotes/{name}"),
        ..local(name, tip_sha)
    }
}

fn tag(name: &str, sha: &str) -> LocalAndRemoteTag {
    LocalAndRemoteTag {
        name: name.into(),
        sha: sha.into(),
        local: None,
        remote: None,
    }
}

fn labels(items: Items) -> Vec<String> {
    items.0.into_iter().map(|(_, item)| item.label).collect()
}

fn context<'a>(logs: &'a [Commit], branches: &'a [Branch]) -> DropContext<'a> {
    DropContext {
        logs: IndexedLog::new(logs),
        branches,
        head_branch_name: None,
    }
}

#[test]
fn diverged_local_branches_merge_or_rebase() {
    let logs = logs();
    let (feature, main) = (local("feature", "d"), local("main", "c"));
    let items = branch_on_branch_items(&feature, &main, &context(&logs, &[]));
    assert_eq!(
        labels(items),
        [
            "Merge feature into main (1 commit)",
            "Rebase feature onto main (1 commit)",
        ]
    );
}

#[test]
fn a_branch_behind_fast_forwards_and_one_ahead_fast_forwards_the_target() {
    let logs = logs();
    let (old, main) = (local("old", "b"), local("main", "c"));
    let behind = branch_on_branch_items(&old, &main, &context(&logs, &[]));
    assert_eq!(labels(behind), ["Fast-forward old to main (1 commit)"]);

    let ahead = branch_on_branch_items(&main, &old, &context(&logs, &[]));
    assert_eq!(
        labels(ahead),
        [
            "Fast-forward old to main (1 commit)",
            "Merge main into old (1 commit)",
        ]
    );
}

#[test]
fn interactive_rebase_only_for_the_checked_out_branch() {
    let logs = logs();
    let (feature, main) = (local("feature", "d"), local("main", "c"));
    let mut drop_context = context(&logs, &[]);
    drop_context.head_branch_name = Some("feature");
    let items = branch_on_branch_items(&feature, &main, &drop_context);
    assert!(labels(items).contains(&"Interactive rebase feature onto main (1 commit)".to_string()));
}

#[test]
fn a_remote_branch_only_merges_into_a_local_one() {
    let logs = logs();
    let origin_feature = remote("origin/feature", "d");
    let main = local("main", "c");
    assert!(is_branch_target(
        &origin_feature,
        &main,
        &IndexedLog::new(&logs)
    ));
    assert!(!is_branch_target(
        &origin_feature,
        &remote("origin/main", "c"),
        &IndexedLog::new(&logs)
    ));
    let items = branch_on_branch_items(&origin_feature, &main, &context(&logs, &[]));
    assert_eq!(labels(items), ["Merge origin/feature into main (1 commit)"]);
}

#[test]
fn a_remote_branch_behind_a_local_one_is_no_target() {
    let logs = logs();
    assert!(!is_branch_target(
        &remote("origin/main", "b"),
        &local("main", "c"),
        &IndexedLog::new(&logs)
    ));
}

#[test]
fn pushes_a_branch_ahead_of_its_upstream_dropped_on_it() {
    let logs = logs();
    let main = Branch {
        upstream: Some("origin/main".into()),
        push_target: Some("origin/main".into()),
        ..local("main", "c")
    };
    let branches = [main.clone(), remote("origin/main", "b")];
    let items = branch_on_branch_items(&main, &branches[1], &context(&logs, &branches))
        .into_groups(|_| None);
    let push_group = items
        .iter()
        .find(|group| group.moved == "origin/main")
        .unwrap();
    assert_eq!(
        push_group.items[0].label,
        "Push main to origin/main (1 commit)"
    );
    assert_eq!(
        push_group.items[0].action,
        DropAction::Push {
            branch: "main".into(),
            remote_ref: "origin/main".into()
        }
    );
}

#[test]
fn groups_items_by_the_branch_they_move_and_disables_other_worktrees() {
    let logs = logs();
    let (feature, main) = (local("feature", "d"), local("main", "c"));
    let groups = branch_on_branch_items(&feature, &main, &context(&logs, &[]))
        .into_groups(|name| (name == "main").then(|| "/repos/other".to_string()));
    assert_eq!(groups.len(), 2);
    assert_eq!(
        groups[0].header(),
        "Updates main, checked out in worktree other"
    );
    assert_eq!(groups[1].header(), "Updates feature");
}

#[test]
fn a_tag_fast_forwards_to_a_descendant_branch_else_merges() {
    let logs = logs();
    let items = tag_on_branch_items(
        &tag("v1", "b"),
        &local("main", "c"),
        &IndexedLog::new(&logs),
    );
    assert_eq!(labels(items), ["Fast-forward tag v1 to main"]);
    let items = tag_on_branch_items(
        &tag("v1", "d"),
        &local("main", "c"),
        &IndexedLog::new(&logs),
    );
    assert_eq!(labels(items), ["Merge v1 into main"]);
    assert!(!is_branch_target_of_tag(
        &tag("v1", "c"),
        &local("main", "c")
    ));
}

#[test]
fn a_branch_dropped_on_a_tag_resets_on_it() {
    let items = branch_on_tag_items(&local("main", "c"), &tag("v1", "b"));
    assert_eq!(labels(items), ["Reset main on v1"]);
    assert!(
        labels(branch_on_tag_items(
            &remote("origin/main", "c"),
            &tag("v1", "b")
        ))
        .is_empty()
    );
}

#[test]
fn a_commit_offers_its_branches_items_then_a_reset() {
    let logs = logs();
    let main = local("main", "c");
    let chips = Chips {
        branches: vec![&main],
        tags: &[],
    };
    let items = commit_items(
        &DragItem::Branch(local("feature", "d")),
        "c",
        &chips,
        &context(&logs, &[]),
    );
    let labels = labels(items);
    assert_eq!(labels.last().unwrap(), "Reset feature to c");
    assert!(labels.contains(&"Merge feature into main (1 commit)".to_string()));
}

#[test]
fn a_commit_skips_a_remote_branch_on_the_same_commit_as_its_local_branch() {
    let logs = logs();
    let main = Branch {
        upstream: Some("origin/main".into()),
        ..local("main", "c")
    };
    let origin_main = remote("origin/main", "c");
    let origin_other = remote("origin/other", "c");
    let chips = Chips {
        branches: vec![&main, &origin_main, &origin_other],
        tags: &[],
    };
    let items = commit_items(
        &DragItem::Branch(local("feature", "d")),
        "c",
        &chips,
        &context(&logs, &[]),
    );
    let labels = labels(items);
    assert!(labels.contains(&"Rebase feature onto main (1 commit)".to_string()));
    assert!(!labels.iter().any(|label| label.contains("origin/main")));
    assert!(labels.iter().any(|label| label.contains("origin/other")));
}

#[test]
fn a_tag_moves_to_a_commit_with_a_local_branch() {
    let logs = logs();
    let main = local("main", "c");
    let chips = Chips {
        branches: vec![&main],
        tags: &[],
    };
    let dragged = DragItem::Tag(tag("v1", "b"));
    let items = commit_items(&dragged, "c", &chips, &context(&logs, &[]));
    assert_eq!(labels(items), ["Move tag v1 to c"]);
    assert!(!is_commit_target(
        &dragged,
        INDEX_ROW_SHA,
        &chips,
        &IndexedLog::new(&logs)
    ));
    assert!(!is_commit_target(
        &dragged,
        "a",
        &no_chips(),
        &IndexedLog::new(&logs)
    ));
}

#[test]
fn only_rows_with_a_target_chip_are_targets() {
    let logs = logs();
    let dragged = DragItem::Branch(local("feature", "d"));
    assert!(!is_commit_target(
        &dragged,
        "a",
        &no_chips(),
        &IndexedLog::new(&logs)
    ));
    let tags = [tag("v1", "a")];
    let chips = Chips {
        branches: Vec::new(),
        tags: &tags,
    };
    assert!(is_commit_target(
        &dragged,
        "a",
        &chips,
        &IndexedLog::new(&logs)
    ));
}

#[test]
fn a_remote_branch_only_targets_commits_with_a_local_branch() {
    let logs = logs();
    let dragged = DragItem::Branch(remote("origin/feature", "d"));
    let main = local("main", "c");
    let chips = Chips {
        branches: vec![&main],
        tags: &[],
    };
    assert!(!is_commit_target(
        &dragged,
        "a",
        &no_chips(),
        &IndexedLog::new(&logs)
    ));
    assert!(is_commit_target(
        &dragged,
        "c",
        &chips,
        &IndexedLog::new(&logs)
    ));
}

fn no_chips() -> Chips<'static> {
    Chips {
        branches: Vec::new(),
        tags: &[],
    }
}

#[test]
fn pushing_behind_the_remote_branch_asks_first() {
    let logs = logs();
    assert_eq!(
        push_plan("c", Some("b"), &IndexedLog::new(&logs)),
        PushPlan::Push
    );
    assert_eq!(
        push_plan("c", None, &IndexedLog::new(&logs)),
        PushPlan::Push
    );
    assert_eq!(
        push_plan("b", Some("c"), &IndexedLog::new(&logs)),
        PushPlan::BehindRemote { is_diverged: false }
    );
    assert_eq!(
        push_plan("d", Some("c"), &IndexedLog::new(&logs)),
        PushPlan::BehindRemote { is_diverged: true }
    );
}

#[test]
fn runs_without_checking_out_unless_needed() {
    let fast_forward = DropAction::FastForward {
        branch: "old".into(),
        to: "main".into(),
    };
    assert_eq!(git_steps(&fast_forward, None), [["fetch", ".", "main:old"]]);
    assert_eq!(
        git_steps(&fast_forward, Some("old")),
        [["merge", "--ff-only", "main"]]
    );

    let merge = DropAction::Merge {
        source: "feature".into(),
        target: "main".into(),
    };
    assert_eq!(
        git_steps(&merge, None),
        [
            vec!["checkout", "main"],
            vec!["merge", "--no-ff", "feature"]
        ]
    );
    assert_eq!(
        git_steps(&merge, Some("main")),
        [["merge", "--no-ff", "feature"]]
    );

    let rebase = DropAction::Rebase {
        branch: "feature".into(),
        onto: "main".into(),
    };
    assert_eq!(
        git_steps(&rebase, None),
        [["rebase", "--autostash", "--empty=drop", "main", "feature"]]
    );

    let reset = DropAction::Reset {
        branch: "main".into(),
        to: "v1".into(),
    };
    assert_eq!(git_steps(&reset, None), [["branch", "-f", "main", "v1"]]);
    assert_eq!(git_steps(&reset, Some("main")), [["reset", "--keep", "v1"]]);

    let push = DropAction::Push {
        branch: "main".into(),
        remote_ref: "origin/main".into(),
    };
    assert_eq!(git_steps(&push, None), [["push", "origin", "main:main"]]);
}
