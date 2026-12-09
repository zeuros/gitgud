//! Which rows drag and which accept a drop.

use super::*;

/// A remote branch is updated by pushing: dropped, it only merges into a local branch.
pub fn is_branch_target(source: &Branch, target: &Branch, logs: &[Commit]) -> bool {
    if source.tip_sha == target.tip_sha {
        return false;
    }
    source.is_local() || (target.is_local() && !is_ancestor(&source.tip_sha, &target.tip_sha, logs))
}

pub fn is_tag_target_of_branch(source: &Branch, tag: &LocalAndRemoteTag) -> bool {
    source.is_local() && tag.sha != source.tip_sha
}

pub fn is_branch_target_of_tag(tag: &LocalAndRemoteTag, target: &Branch) -> bool {
    target.is_local() && target.tip_sha != tag.sha
}

/// Whether dropping `dragged` on the log row of `sha` can do something: one of its chips is a target, as in the
/// left panel.
pub fn is_commit_target(dragged: &DragItem, sha: &str, chips: &Chips, logs: &[Commit]) -> bool {
    if sha == INDEX_ROW_SHA {
        return false;
    }
    match dragged {
        DragItem::Branch(source) => {
            chips
                .branches
                .iter()
                .any(|target| is_branch_target(source, target, logs))
                || chips
                    .tags
                    .iter()
                    .any(|tag| is_tag_target_of_branch(source, tag))
        }
        DragItem::Tag(tag) => chips
            .branches
            .iter()
            .any(|target| is_branch_target_of_tag(tag, target)),
    }
}

/// The ref a left panel row drags, if any.
pub(super) fn drag_item_of(item: &Item) -> Option<DragItem> {
    match item {
        Item::LocalBranch(branch) | Item::RemoteBranch(branch) => {
            Some(DragItem::Branch(branch.clone()))
        }
        Item::Tag(tag) if tag.local.is_some() => Some(DragItem::Tag(tag.clone())),
        _ => None,
    }
}

/// Whether a left panel row can be dragged: its branch or local tag.
pub fn is_left_panel_drag_source(item: &Item) -> bool {
    drag_item_of(item).is_some()
}

/// The ref a log row drags: its first branch, else its first local tag.
pub(super) fn log_drag_item(repo: &Repo, sha: &str) -> Option<DragItem> {
    if sha == INDEX_ROW_SHA {
        return None;
    }
    let branch = repo
        .branch_pairs_at(sha)
        .first()
        .and_then(|pair| pair.local_branch.or(pair.remote_branch))
        .cloned();
    branch.map(DragItem::Branch).or_else(|| {
        let tags = repo.tags_by_sha_and_name().get(sha)?;
        let tag = tags.iter().find(|tag| tag.local.is_some())?;
        Some(DragItem::Tag(tag.clone()))
    })
}

/// Whether a log row can be dragged: it shows a branch or a local tag.
pub fn is_log_drag_source(repo: &Repo, sha: &str) -> bool {
    log_drag_item(repo, sha).is_some()
}

/// The branches and tags a log row shows.
pub struct Chips<'a> {
    pub branches: Vec<&'a Branch>,
    pub tags: &'a [LocalAndRemoteTag],
}

pub(super) fn chips_at<'a>(repo: &'a Repo, sha: &str) -> Chips<'a> {
    Chips {
        branches: repo
            .data()
            .branches
            .iter()
            .filter(|branch| branch.tip_sha == sha)
            .collect(),
        tags: repo
            .tags_by_sha_and_name()
            .get(sha)
            .map_or(&[], Vec::as_slice),
    }
}
