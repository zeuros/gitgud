use super::*;
use gitgud_git::branch::{Branch, BranchType};

fn branch(name: &str, branch_type: BranchType, is_head_pointed: bool) -> Branch {
    Branch {
        name: name.to_string(),
        upstream: None,
        push_target: None,
        tip_sha: "abc".to_string(),
        branch_type,
        ref_name: String::new(),
        is_head_pointed,
    }
}

#[test]
fn shows_a_checked_out_branch_with_its_remote() {
    let local = branch("main", BranchType::Local, true);
    let remote = branch("origin/main", BranchType::Remote, false);
    let chip = Chip::Branch(LocalAndRemoteBranch {
        local_branch: Some(&local),
        remote_branch: Some(&remote),
    });
    assert_eq!(
        chip_text(&chip, |_| false),
        format!("{CHECK} main {LAPTOP} {GITHUB}")
    );
}

#[test]
fn shows_a_remote_branch_without_its_remote_name() {
    let remote = branch("origin/feature", BranchType::Remote, false);
    let chip = Chip::Branch(LocalAndRemoteBranch {
        local_branch: None,
        remote_branch: Some(&remote),
    });
    assert_eq!(chip_text(&chip, |_| false), format!("feature {GITHUB}"));
}

#[test]
fn marks_a_branch_checked_out_in_another_worktree() {
    let local = branch("feature", BranchType::Local, false);
    let chip = Chip::Branch(LocalAndRemoteBranch {
        local_branch: Some(&local),
        remote_branch: None,
    });
    assert_eq!(
        chip_text(&chip, |name| name == "feature"),
        format!("feature {TREE} {LAPTOP}")
    );
}

#[test]
fn lists_the_detached_head_first() {
    let mut repo = Repo::new("/repo");
    repo.update_data(|data| {
        data.detached_head_sha = Some("abc".to_string());
        data.branches = vec![branch("main", BranchType::Local, false)];
    });
    let chips = chips_at(&repo, "abc");
    assert_eq!(chips.len(), 2);
    assert_eq!(chips[0], Chip::DetachedHead);
    assert!(chips_at(&repo, "other").is_empty());
}

#[test]
fn a_chip_fits_its_text_with_padding_up_to_the_column() {
    assert_eq!(chip_width(30.0, 200.0), 30.0 + 2.0 * PADDING_X);
    assert_eq!(chip_width(300.0, 200.0), 200.0);
}

fn tag(local: bool, remote: bool) -> LocalAndRemoteTag {
    let side = gitgud_git::tag::Tag {
        name: "v1".to_string(),
        sha: "abc".to_string(),
        message: None,
    };
    LocalAndRemoteTag {
        name: "v1".to_string(),
        sha: "abc".to_string(),
        local: local.then(|| side.clone()),
        remote: remote.then_some(side),
    }
}

#[test]
fn a_branch_chip_drags_its_local_branch_else_its_remote_one() {
    let local = branch("main", BranchType::Local, false);
    let remote = branch("origin/main", BranchType::Remote, false);
    let both = Chip::Branch(LocalAndRemoteBranch {
        local_branch: Some(&local),
        remote_branch: Some(&remote),
    });
    let remote_only = Chip::Branch(LocalAndRemoteBranch {
        local_branch: None,
        remote_branch: Some(&remote),
    });
    assert_eq!(drag_item(&both), Some(DragItem::Branch(local.clone())));
    assert_eq!(
        drag_item(&remote_only),
        Some(DragItem::Branch(remote.clone()))
    );
}

#[test]
fn only_a_local_tag_chip_drags_and_the_detached_head_never() {
    let local_tag = tag(true, true);
    let remote_tag = tag(false, true);
    assert_eq!(
        drag_item(&Chip::Tag(&local_tag)),
        Some(DragItem::Tag(local_tag.clone()))
    );
    assert_eq!(drag_item(&Chip::Tag(&remote_tag)), None);
    assert_eq!(drag_item(&Chip::DetachedHead), None);
}

#[test]
fn finds_the_chip_under_the_pointer() {
    let chip_rects = [
        Rect::from_min_size(pos2(0.0, 0.0), vec2(50.0, 26.0)),
        Rect::from_min_size(pos2(0.0, 30.0), vec2(80.0, 26.0)),
    ];
    assert_eq!(chip_index_at(&chip_rects, pos2(10.0, 40.0)), Some(1));
    assert_eq!(chip_index_at(&chip_rects, pos2(60.0, 10.0)), None);
}
