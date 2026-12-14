//! Dragging branches and tags onto commits and branches: merge, rebase, push, move a tag.

use egui::{
    Area, Context, CursorIcon, DragAndDrop, FontId, Frame, Id, Key, Order, Rect, Response, Stroke,
    StrokeKind, Ui, vec2,
};
use gitgud_core::repos::{INDEX_ROW_SHA, Refresh, Repo};
use gitgud_git::branch::{Branch, parse_remote, remote_ref_of};
use gitgud_git::log::IndexedLog;
use gitgud_git::log::{commit_count, count_commits_not_in, is_ancestor};
use gitgud_git::tag::LocalAndRemoteTag;

use crate::app::ViewContext;
use crate::dialogs::Dialog;
use crate::dialogs::behind_remote::BehindRemote;
use crate::dialogs::interactive_rebase::InteractiveRebase;
use crate::left_panel::tree::{Item, Node};
use crate::{fonts, theme};

mod items;
mod menu;
mod steps;
mod targets;

use items::*;
use menu::*;
pub use steps::*;
pub use targets::*;

/// What is being dragged.
#[derive(Clone, Debug, PartialEq)]
pub enum DragItem {
    Branch(Branch),
    /// A local tag; a tag only on the remote can't be moved.
    Tag(LocalAndRemoteTag),
}

impl DragItem {
    fn label(&self) -> String {
        match self {
            DragItem::Branch(branch) => branch.name.clone(),
            DragItem::Tag(tag) => format!("Tag {}", tag.name),
        }
    }
}

/// What a drop menu item runs.
#[derive(Clone, Debug, PartialEq)]
pub enum DropAction {
    /// Moves local branch `branch` up to `to`, without checking it out.
    FastForward {
        branch: String,
        to: String,
    },
    /// Merges `source` (a branch or tag) into local branch `target`, checking it out first.
    Merge {
        source: String,
        target: String,
    },
    Rebase {
        branch: String,
        onto: String,
    },
    /// Opens the interactive rebase of the checked out branch.
    InteractiveRebase {
        onto: String,
    },
    Push {
        branch: String,
        remote_ref: String,
    },
    /// Points local branch `branch` to `to`, keeping the working tree's changes when it's checked out.
    Reset {
        branch: String,
        to: String,
    },
    MoveTag {
        tag: String,
        to: String,
    },
}

impl DropAction {
    /// 2.x's icon for the item.
    fn icon(&self) -> &'static str {
        match self {
            DropAction::FastForward { .. } => fonts::FORWARD,
            DropAction::Merge { .. } => fonts::COMPRESS,
            DropAction::Rebase { .. } => fonts::CODE_FORK,
            DropAction::InteractiveRebase { .. } => fonts::LIST_OL,
            DropAction::Push { .. } => fonts::CLOUD_UPLOAD,
            DropAction::Reset { .. } => fonts::UNDO,
            DropAction::MoveTag { .. } => fonts::TAG,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MenuItem {
    pub label: String,
    pub action: DropAction,
}

/// The items moving one branch, under a header naming it.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuGroup {
    pub moved: String,
    /// The worktree that has `moved` checked out, when not the current one: its items are disabled.
    pub other_worktree_path: Option<String>,
    pub items: Vec<MenuItem>,
}

impl MenuGroup {
    fn header(&self) -> String {
        match &self.other_worktree_path {
            Some(path) => format!(
                "Updates {}, checked out in worktree {}",
                self.moved,
                folder_name(path)
            ),
            None => format!("Updates {}", self.moved),
        }
    }
}

/// The repository facts a drop menu depends on.
pub struct DropContext<'a> {
    pub logs: IndexedLog<'a>,
    pub branches: &'a [Branch],
    pub head_branch_name: Option<&'a str>,
}

impl DropContext<'_> {
    fn of(repo: &Repo) -> DropContext<'_> {
        DropContext {
            logs: repo.indexed_log(),
            branches: &repo.data().branches,
            head_branch_name: repo.head_branch().map(|branch| branch.name.as_str()),
        }
    }
}

/// Items added to the menu, each with the branch (or tag) it moves; grouped in their first-added order.
#[derive(Default)]
struct Items(Vec<(String, MenuItem)>);

impl Items {
    fn add(&mut self, moved: &str, label: String, action: DropAction) {
        self.0.push((moved.to_string(), MenuItem { label, action }));
    }

    fn into_groups(self, other_worktree_of: impl Fn(&str) -> Option<String>) -> Vec<MenuGroup> {
        let mut groups: Vec<MenuGroup> = Vec::new();
        for (moved, item) in self.0 {
            match groups.iter_mut().find(|group| group.moved == moved) {
                Some(group) => group.items.push(item),
                None => groups.push(MenuGroup {
                    other_worktree_path: other_worktree_of(&moved),
                    moved,
                    items: vec![item],
                }),
            }
        }
        groups
    }
}

/// Makes a left panel row a drag source or a drop target.
pub fn left_panel_row(ui: &mut Ui, response: &Response, node: &Node, view: &mut ViewContext) {
    if let Some(item) = drag_item_of(&node.item) {
        response.dnd_set_drag_payload(item);
    }
    draw_overlays(ui, view);

    let Some(dragged) = DragAndDrop::payload::<DragItem>(ui.ctx()) else {
        return;
    };
    let repos = view.repos;
    let Some(repo) = repos.current() else { return };
    let logs = &repo.indexed_log();
    let is_target = match (&*dragged, &node.item) {
        (DragItem::Branch(source), Item::LocalBranch(target) | Item::RemoteBranch(target)) => {
            is_branch_target(source, target, logs)
        }
        (DragItem::Branch(source), Item::Tag(tag)) => is_tag_target_of_branch(source, tag),
        (DragItem::Tag(tag), Item::LocalBranch(target)) => is_branch_target_of_tag(tag, target),
        _ => false,
    };
    if !is_target {
        return;
    }
    highlight_target(ui, response.rect.shrink(1.0), response.contains_pointer());

    let Some(dragged) = response.dnd_release_payload::<DragItem>() else {
        return;
    };
    let context = DropContext::of(repo);
    let items = match (&*dragged, &node.item) {
        (DragItem::Branch(source), Item::LocalBranch(target) | Item::RemoteBranch(target)) => {
            branch_on_branch_items(source, target, &context)
        }
        (DragItem::Branch(source), Item::Tag(tag)) => branch_on_tag_items(source, tag),
        (DragItem::Tag(tag), Item::LocalBranch(target)) => tag_on_branch_items(tag, target, logs),
        _ => Items::default(),
    };
    open_menu(
        ui.ctx(),
        items.into_groups(|name| repo.other_worktree_of(name)),
    );
}

/// How a drop target is highlighted while a drag is under way.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DropHighlight {
    Candidate,
    Hovered,
}

/// The highlight of a log row as a drop target for the dragged item, if it is one; `sha` is the row's commit, or
/// the working tree's row.
pub fn log_row_highlight(
    ui: &Ui,
    response: &Response,
    repo: &Repo,
    sha: &str,
) -> Option<DropHighlight> {
    let dragged = DragAndDrop::payload::<DragItem>(ui.ctx())?;
    let chips = chips_at(repo, sha);
    if !is_commit_target(&dragged, sha, &chips, &repo.indexed_log()) {
        return None;
    }
    Some(if response.contains_pointer() {
        DropHighlight::Hovered
    } else {
        DropHighlight::Candidate
    })
}

/// Makes a log row a drop target, outlining the row when it has no chips to light up (`has_chips`).
pub fn log_row(
    ui: &mut Ui,
    response: &Response,
    highlight: Option<DropHighlight>,
    has_chips: bool,
    repo: &Repo,
    sha: &str,
    view: &mut ViewContext,
) {
    draw_overlays(ui, view);

    let Some(highlight) = highlight else {
        return;
    };
    if !has_chips {
        highlight_target(
            ui,
            response.rect.shrink(1.0),
            highlight == DropHighlight::Hovered,
        );
    }

    let Some(dragged) = response.dnd_release_payload::<DragItem>() else {
        return;
    };
    let chips = chips_at(repo, sha);
    let items = commit_items(&dragged, sha, &chips, &DropContext::of(repo));
    open_menu(
        ui.ctx(),
        items.into_groups(|name| repo.other_worktree_of(name)),
    );
}

#[cfg(test)]
mod tests;
