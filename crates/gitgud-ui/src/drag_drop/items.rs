//! The menu items offered by a drop.

use super::*;

/// The menu for a branch dropped on another.
pub(super) fn branch_on_branch_items(
    source: &Branch,
    target: &Branch,
    context: &DropContext,
) -> Items {
    let mut items = Items::default();
    add_branch_on_branch_items(&mut items, source, target, context);
    items
}

pub(super) fn add_branch_on_branch_items(
    items: &mut Items,
    source: &Branch,
    target: &Branch,
    context: &DropContext,
) {
    let logs = &context.logs;
    let behind = is_ancestor(&source.tip_sha, &target.tip_sha, logs);
    let ahead = is_ancestor(&target.tip_sha, &source.tip_sha, logs);
    let source_only = commit_count(count_commits_not_in(&source.tip_sha, &target.tip_sha, logs));
    let target_only = commit_count(count_commits_not_in(&target.tip_sha, &source.tip_sha, logs));
    let (source_name, target_name) = (source.name.as_str(), target.name.as_str());

    if source.is_local() {
        // Rebase is a no-op unless the branches diverged; merging an ahead branch still makes a merge commit
        if behind {
            items.add(
                source_name,
                format!("Fast-forward {source_name} to {target_name} ({target_only})"),
                DropAction::FastForward {
                    branch: source_name.into(),
                    to: target_name.into(),
                },
            );
        }
        if ahead && target.is_local() {
            items.add(
                target_name,
                format!("Fast-forward {target_name} to {source_name} ({source_only})"),
                DropAction::FastForward {
                    branch: target_name.into(),
                    to: source_name.into(),
                },
            );
        }
        if !behind && target.is_local() {
            items.add(
                target_name,
                format!("Merge {source_name} into {target_name} ({source_only})"),
                DropAction::Merge {
                    source: source_name.into(),
                    target: target_name.into(),
                },
            );
        }
        if !behind && !ahead {
            if !target.is_local() {
                items.add(
                    source_name,
                    format!("Merge {target_name} into {source_name} ({target_only})"),
                    DropAction::Merge {
                        source: target_name.into(),
                        target: source_name.into(),
                    },
                );
            }
            items.add(
                source_name,
                format!("Rebase {source_name} onto {target_name} ({source_only})"),
                DropAction::Rebase {
                    branch: source_name.into(),
                    onto: target_name.into(),
                },
            );
        }
        // Still useful when ahead: reword or squash the commits target doesn't have yet
        if !behind && context.head_branch_name == Some(source_name) {
            items.add(
                source_name,
                format!("Interactive rebase {source_name} onto {target_name} ({source_only})"),
                DropAction::InteractiveRebase {
                    onto: target_name.into(),
                },
            );
        }
        if let Some((remote_ref, label)) = push_item(source, target, context) {
            items.add(
                &remote_ref.clone(),
                label,
                DropAction::Push {
                    branch: source_name.into(),
                    remote_ref,
                },
            );
        }
    } else if target.is_local() && !behind {
        items.add(
            target_name,
            format!("Merge {source_name} into {target_name} ({source_only})"),
            DropAction::Merge {
                source: source_name.into(),
                target: target_name.into(),
            },
        );
    }
}

/// Pushing to the upstream; nothing to send when the branch is only behind it.
pub(super) fn push_item(
    source: &Branch,
    target: &Branch,
    context: &DropContext,
) -> Option<(String, String)> {
    let remote_ref = remote_ref_of(target);
    if source.upstream.as_deref() != Some(remote_ref.as_str()) {
        return None;
    }
    let remote_tip_sha = &context
        .branches
        .iter()
        .find(|branch| branch.is_remote() && branch.name == remote_ref)?
        .tip_sha;
    if *remote_tip_sha == source.tip_sha
        || is_ancestor(&source.tip_sha, remote_tip_sha, &context.logs)
    {
        return None;
    }
    let count = commit_count(count_commits_not_in(
        &source.tip_sha,
        remote_tip_sha,
        &context.logs,
    ));
    let label = format!("Push {} to {remote_ref} ({count})", source.name);
    Some((remote_ref, label))
}

/// The menu for a branch dropped on a tag: reset the branch there.
pub(super) fn branch_on_tag_items(source: &Branch, tag: &LocalAndRemoteTag) -> Items {
    let mut items = Items::default();
    if is_tag_target_of_branch(source, tag) {
        items.add(
            &source.name,
            format!("Reset {} on {}", source.name, tag.name),
            DropAction::Reset {
                branch: source.name.clone(),
                to: tag.name.clone(),
            },
        );
    }
    items
}

/// The menu for a tag dropped on a local branch: move the tag up to it, else merge the tag into it.
pub(super) fn tag_on_branch_items(
    tag: &LocalAndRemoteTag,
    target: &Branch,
    logs: &IndexedLog,
) -> Items {
    let mut items = Items::default();
    if !is_branch_target_of_tag(tag, target) {
        return items;
    }
    if is_ancestor(&tag.sha, &target.tip_sha, logs) {
        items.add(
            &tag.name,
            format!("Fast-forward tag {} to {}", tag.name, target.name),
            DropAction::MoveTag {
                tag: tag.name.clone(),
                to: target.name.clone(),
            },
        );
    } else {
        items.add(
            &target.name,
            format!("Merge {} into {}", tag.name, target.name),
            DropAction::Merge {
                source: tag.name.clone(),
                target: target.name.clone(),
            },
        );
    }
    items
}

/// The menu for a drop on the log row of `sha`, showing `chips`.
pub(super) fn commit_items(
    dragged: &DragItem,
    sha: &str,
    chips: &Chips,
    context: &DropContext,
) -> Items {
    let mut items = Items::default();
    let branches_at_sha = &chips.branches;
    if !is_commit_target(dragged, sha, chips, &context.logs) {
        return items;
    }
    let short_sha = &sha[..sha.len().min(7)];
    match dragged {
        DragItem::Branch(source) => {
            for target in branches_at_sha {
                // A remote branch on the same commit as its local branch adds nothing
                let has_local_twin = !target.is_local()
                    && branches_at_sha
                        .iter()
                        .any(|branch| branch.upstream.as_deref() == Some(target.name.as_str()));
                if !has_local_twin && is_branch_target(source, target, &context.logs) {
                    add_branch_on_branch_items(&mut items, source, target, context);
                }
            }
            if source.is_local() {
                items.add(
                    &source.name,
                    format!("Reset {} to {short_sha}", source.name),
                    DropAction::Reset {
                        branch: source.name.clone(),
                        to: sha.into(),
                    },
                );
            }
        }
        DragItem::Tag(tag) => {
            items.add(
                &tag.name,
                format!("Move tag {} to {short_sha}", tag.name),
                DropAction::MoveTag {
                    tag: tag.name.clone(),
                    to: sha.into(),
                },
            );
            if !is_ancestor(&tag.sha, sha, &context.logs) {
                for target in branches_at_sha.iter().filter(|branch| branch.is_local()) {
                    items.add(
                        &target.name,
                        format!("Merge {} into {}", tag.name, target.name),
                        DropAction::Merge {
                            source: tag.name.clone(),
                            target: target.name.clone(),
                        },
                    );
                }
            }
        }
    }
    items
}
