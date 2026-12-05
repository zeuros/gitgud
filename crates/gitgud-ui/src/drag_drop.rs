//! Dragging branches and tags onto commits and branches: merge, rebase, push, move a tag.

use egui::{
    Area, Context, CursorIcon, DragAndDrop, FontId, Frame, Id, Key, Order, Response, Stroke,
    StrokeKind, Ui, vec2,
};
use gitgud_core::repos::{INDEX_ROW_SHA, Refresh, Repo};
use gitgud_git::branch::{Branch, parse_remote, remote_ref_of};
use gitgud_git::commit::Commit;
use gitgud_git::log::{commit_count, count_commits_not_in, is_ancestor};
use gitgud_git::tag::LocalAndRemoteTag;

use crate::app::ViewContext;
use crate::dialogs::Dialog;
use crate::dialogs::behind_remote::BehindRemote;
use crate::dialogs::interactive_rebase::InteractiveRebase;
use crate::left_panel::tree::{Item, Node};
use crate::theme;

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
    pub logs: &'a [Commit],
    pub branches: &'a [Branch],
    pub head_branch_name: Option<&'a str>,
}

impl DropContext<'_> {
    fn of(repo: &Repo) -> DropContext<'_> {
        DropContext {
            logs: &repo.data().logs,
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

/// Whether dropping `dragged` on the log row of `sha` can do something, without walking the log.
pub fn is_commit_target(dragged: &DragItem, sha: &str, branches_at_sha: &[&Branch]) -> bool {
    if sha == INDEX_ROW_SHA {
        return false;
    }
    match dragged {
        DragItem::Branch(source) => {
            sha != source.tip_sha
                && (source.is_local() || branches_at_sha.iter().any(|branch| branch.is_local()))
        }
        DragItem::Tag(tag) => sha != tag.sha,
    }
}

/// The menu for a branch dropped on another.
fn branch_on_branch_items(source: &Branch, target: &Branch, context: &DropContext) -> Items {
    let mut items = Items::default();
    add_branch_on_branch_items(&mut items, source, target, context);
    items
}

fn add_branch_on_branch_items(
    items: &mut Items,
    source: &Branch,
    target: &Branch,
    context: &DropContext,
) {
    let logs = context.logs;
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
fn push_item(source: &Branch, target: &Branch, context: &DropContext) -> Option<(String, String)> {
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
        || is_ancestor(&source.tip_sha, remote_tip_sha, context.logs)
    {
        return None;
    }
    let count = commit_count(count_commits_not_in(
        &source.tip_sha,
        remote_tip_sha,
        context.logs,
    ));
    let label = format!("Push {} to {remote_ref} ({count})", source.name);
    Some((remote_ref, label))
}

/// The menu for a branch dropped on a tag: reset the branch there.
fn branch_on_tag_items(source: &Branch, tag: &LocalAndRemoteTag) -> Items {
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
fn tag_on_branch_items(tag: &LocalAndRemoteTag, target: &Branch, logs: &[Commit]) -> Items {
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

/// The menu for a drop on the log row of `sha`, holding the branches `branches_at_sha`.
fn commit_items(
    dragged: &DragItem,
    sha: &str,
    branches_at_sha: &[&Branch],
    context: &DropContext,
) -> Items {
    let mut items = Items::default();
    if !is_commit_target(dragged, sha, branches_at_sha) {
        return items;
    }
    let short_sha = &sha[..sha.len().min(7)];
    match dragged {
        DragItem::Branch(source) => {
            for target in branches_at_sha {
                if is_branch_target(source, target, context.logs) {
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
            if !is_ancestor(&tag.sha, sha, context.logs) {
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

/// What running a push does: push, or ask first when the remote branch has commits the local one lacks.
#[derive(Debug, PartialEq)]
pub enum PushPlan {
    Push,
    BehindRemote { is_diverged: bool },
}

pub fn push_plan(local_tip_sha: &str, remote_tip_sha: Option<&str>, logs: &[Commit]) -> PushPlan {
    let Some(remote_tip_sha) = remote_tip_sha else {
        return PushPlan::Push;
    };
    let behind = count_commits_not_in(remote_tip_sha, local_tip_sha, logs) > 0;
    if !behind {
        return PushPlan::Push;
    }
    let ahead = count_commits_not_in(local_tip_sha, remote_tip_sha, logs) > 0;
    PushPlan::BehindRemote { is_diverged: ahead }
}

/// The git commands running `action`, one after the other.
pub fn git_steps(action: &DropAction, head_branch_name: Option<&str>) -> Vec<Vec<String>> {
    let is_head = |branch: &str| head_branch_name == Some(branch);
    let step = |args: &[&str]| args.iter().map(|arg| arg.to_string()).collect::<Vec<_>>();
    match action {
        // git won't fetch into the checked out branch; `fetch .` refuses updates that aren't fast-forwards
        DropAction::FastForward { branch, to } if is_head(branch) => {
            vec![step(&["merge", "--ff-only", to])]
        }
        DropAction::FastForward { branch, to } => {
            vec![step(&["fetch", ".", &format!("{to}:{branch}")])]
        }
        DropAction::Merge { source, target } if is_head(target) => vec![step(&["merge", source])],
        DropAction::Merge { source, target } => {
            vec![step(&["checkout", target]), step(&["merge", source])]
        }
        DropAction::Rebase { branch, onto } if is_head(branch) => {
            vec![step(&["rebase", "--empty=drop", onto])]
        }
        DropAction::Rebase { branch, onto } => {
            vec![step(&["rebase", "--empty=drop", onto, branch])]
        }
        DropAction::Reset { branch, to } if is_head(branch) => {
            vec![step(&["reset", "--keep", to])]
        }
        DropAction::Reset { branch, to } => vec![step(&["branch", "-f", branch, to])],
        DropAction::MoveTag { tag, to } => vec![step(&["tag", "-f", tag, to])],
        DropAction::Push { branch, remote_ref } => {
            let remote = parse_remote(remote_ref);
            vec![step(&[
                "push",
                &remote.remote,
                &format!("{branch}:{}", remote.branch),
            ])]
        }
        DropAction::InteractiveRebase { .. } => Vec::new(),
    }
}

fn folder_name(path: &str) -> &str {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(path)
}

/// The menu opened by a drop, until an item is picked or it's dismissed.
#[derive(Clone)]
struct DropMenu {
    position: egui::Pos2,
    groups: Vec<MenuGroup>,
}

fn menu_id() -> Id {
    Id::unique("drag_drop_menu")
}

fn open_menu(ctx: &Context, groups: Vec<MenuGroup>) {
    let Some(position) = ctx.pointer_latest_pos() else {
        return;
    };
    if groups.is_empty() {
        return;
    }
    ctx.data_mut(|data| data.insert_temp(menu_id(), DropMenu { position, groups }));
    ctx.request_repaint();
}

/// True the first time it's called in a pass: the preview and the menu are drawn once, from any row.
fn first_call_this_pass(ctx: &Context) -> bool {
    let id = Id::unique("drag_drop_pass");
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|data| {
        let is_first = data.get_temp::<u64>(id) != Some(pass);
        data.insert_temp(id, pass);
        is_first
    })
}

fn draw_overlays(ui: &Ui, view: &mut ViewContext) {
    let ctx = ui.ctx().clone();
    if !first_call_this_pass(&ctx) {
        return;
    }
    let palette = theme::palette(ui);
    if let Some(dragged) = DragAndDrop::payload::<DragItem>(&ctx)
        && let Some(pointer) = ctx.pointer_latest_pos()
    {
        ctx.set_cursor_icon(CursorIcon::Grabbing);
        let painter = ctx.layer_painter(egui::LayerId::new(
            Order::Tooltip,
            Id::unique("drag_preview"),
        ));
        let galley = painter.layout_no_wrap(
            dragged.label(),
            FontId::proportional(13.0),
            palette.primary_text,
        );
        let rect = egui::Rect::from_min_size(pointer + vec2(12.0, 8.0), galley.size())
            .expand2(vec2(6.0, 3.0));
        painter.rect_filled(rect, 4.0, palette.primary);
        painter.galley(rect.min + vec2(6.0, 3.0), galley, palette.primary_text);
    }
    show_menu(&ctx, palette, view);
}

fn show_menu(ctx: &Context, palette: &theme::Palette, view: &mut ViewContext) {
    let Some(menu) = ctx.data(|data| data.get_temp::<DropMenu>(menu_id())) else {
        return;
    };
    let mut picked = None;
    let area = Area::new(menu_id())
        .order(Order::Foreground)
        .fixed_pos(menu.position)
        .show(ctx, |ui| {
            Frame::menu(ui.style()).show(ui, |ui| {
                ui.set_min_width(220.0);
                for (index, group) in menu.groups.iter().enumerate() {
                    if index > 0 {
                        ui.separator();
                    }
                    ui.label(
                        egui::RichText::new(group.header())
                            .small()
                            .color(palette.text_muted),
                    );
                    let enabled = group.other_worktree_path.is_none();
                    for item in &group.items {
                        let button = egui::Button::new(&item.label).frame(false);
                        if ui.add_enabled(enabled, button).clicked() {
                            picked = Some(item.action.clone());
                        }
                    }
                }
            });
        });
    let pressed_elsewhere = ctx.input(|input| {
        input.pointer.any_pressed()
            && input
                .pointer
                .interact_pos()
                .is_some_and(|pos| !area.response.rect.contains(pos))
    });
    if picked.is_some() || pressed_elsewhere || ctx.input(|input| input.key_pressed(Key::Escape)) {
        ctx.data_mut(|data| data.remove::<DropMenu>(menu_id()));
    }
    if let Some(action) = picked {
        run(&action, view);
    }
}

fn run(action: &DropAction, view: &mut ViewContext) {
    let repos = view.repos;
    let Some(repo) = repos.current() else { return };
    let head_branch_name = repo.head_branch().map(|branch| branch.name.as_str());
    match action {
        DropAction::InteractiveRebase { onto } => {
            view.open_dialog(Dialog::InteractiveRebase(InteractiveRebase::new(onto)));
            return;
        }
        DropAction::Push { branch, remote_ref } => {
            let branches = &repo.data().branches;
            let tip_of = |name: &str, is_local: bool| {
                branches
                    .iter()
                    .find(|candidate| candidate.name == name && candidate.is_local() == is_local)
                    .map(|candidate| candidate.tip_sha.as_str())
            };
            let local_tip_sha = tip_of(branch, true).unwrap_or_default();
            let plan = push_plan(local_tip_sha, tip_of(remote_ref, false), &repo.data().logs);
            if let PushPlan::BehindRemote { is_diverged } = plan {
                view.open_dialog(Dialog::BehindRemote(BehindRemote::new(
                    branch,
                    remote_ref,
                    is_diverged,
                    repo.other_worktree_of(branch),
                )));
                return;
            }
        }
        _ => {}
    }
    let steps = git_steps(action, head_branch_name);
    let steps: Vec<Vec<&str>> = steps
        .iter()
        .map(|args| args.iter().map(String::as_str).collect())
        .collect();
    let steps: Vec<&[&str]> = steps.iter().map(Vec::as_slice).collect();
    view.git_steps(&steps, Refresh::All);
}

fn highlight_target(ui: &Ui, response: &Response, is_hovered: bool) {
    let palette = theme::palette(ui);
    let rect = response.rect.shrink(1.0);
    let painter = ui.painter();
    if is_hovered {
        painter.rect_filled(rect, 3.0, palette.primary.gamma_multiply(0.2));
        painter.rect_stroke(
            rect,
            3.0,
            Stroke::new(2.0, palette.primary),
            StrokeKind::Inside,
        );
    } else {
        let stroke = Stroke::new(1.0, palette.primary.gamma_multiply(0.5));
        painter.rect_stroke(rect, 3.0, stroke, StrokeKind::Inside);
    }
}

/// The ref a left panel row drags, if any.
fn drag_item_of(item: &Item) -> Option<DragItem> {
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
fn log_drag_item(repo: &Repo, sha: &str) -> Option<DragItem> {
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

fn branches_at<'a>(repo: &'a Repo, sha: &str) -> Vec<&'a Branch> {
    repo.data()
        .branches
        .iter()
        .filter(|branch| branch.tip_sha == sha)
        .collect()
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
    let logs = &repo.data().logs;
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
    highlight_target(ui, response, response.contains_pointer());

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

/// Makes a log row (its chips) a drag source or a drop target; `sha` is the row's commit, or the working tree's row.
pub fn log_row(ui: &mut Ui, response: &Response, repo: &Repo, sha: &str, view: &mut ViewContext) {
    if response.drag_started()
        && let Some(item) = log_drag_item(repo, sha)
    {
        response.dnd_set_drag_payload(item);
    }
    draw_overlays(ui, view);

    let Some(dragged) = DragAndDrop::payload::<DragItem>(ui.ctx()) else {
        return;
    };
    let branches_at_sha = branches_at(repo, sha);
    if !is_commit_target(&dragged, sha, &branches_at_sha) {
        return;
    }
    highlight_target(ui, response, response.contains_pointer());

    let Some(dragged) = response.dnd_release_payload::<DragItem>() else {
        return;
    };
    let items = commit_items(&dragged, sha, &branches_at_sha, &DropContext::of(repo));
    open_menu(
        ui.ctx(),
        items.into_groups(|name| repo.other_worktree_of(name)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitgud_git::branch::BranchType;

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
            logs,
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
        assert!(
            labels(items).contains(&"Interactive rebase feature onto main (1 commit)".to_string())
        );
    }

    #[test]
    fn a_remote_branch_only_merges_into_a_local_one() {
        let logs = logs();
        let origin_feature = remote("origin/feature", "d");
        let main = local("main", "c");
        assert!(is_branch_target(&origin_feature, &main, &logs));
        assert!(!is_branch_target(
            &origin_feature,
            &remote("origin/main", "c"),
            &logs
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
            &logs
        ));
    }

    #[test]
    fn pushes_a_branch_ahead_of_its_upstream_dropped_on_it() {
        let logs = logs();
        let main = Branch {
            upstream: Some("origin/main".into()),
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
        let items = tag_on_branch_items(&tag("v1", "b"), &local("main", "c"), &logs);
        assert_eq!(labels(items), ["Fast-forward tag v1 to main"]);
        let items = tag_on_branch_items(&tag("v1", "d"), &local("main", "c"), &logs);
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
        let items = commit_items(
            &DragItem::Branch(local("feature", "d")),
            "c",
            &[&main],
            &context(&logs, &[]),
        );
        let labels = labels(items);
        assert_eq!(labels.last().unwrap(), "Reset feature to c");
        assert!(labels.contains(&"Merge feature into main (1 commit)".to_string()));
    }

    #[test]
    fn a_tag_moves_to_any_commit_but_not_the_working_tree() {
        let logs = logs();
        let dragged = DragItem::Tag(tag("v1", "b"));
        let items = commit_items(&dragged, "a", &[], &context(&logs, &[]));
        assert_eq!(labels(items), ["Move tag v1 to a"]);
        assert!(!is_commit_target(&dragged, INDEX_ROW_SHA, &[]));
        assert!(!is_commit_target(&dragged, "b", &[]));
    }

    #[test]
    fn a_remote_branch_only_targets_commits_with_a_local_branch() {
        let dragged = DragItem::Branch(remote("origin/feature", "d"));
        assert!(!is_commit_target(&dragged, "a", &[]));
        assert!(is_commit_target(&dragged, "c", &[&local("main", "c")]));
    }

    #[test]
    fn pushing_behind_the_remote_branch_asks_first() {
        let logs = logs();
        assert_eq!(push_plan("c", Some("b"), &logs), PushPlan::Push);
        assert_eq!(push_plan("c", None, &logs), PushPlan::Push);
        assert_eq!(
            push_plan("b", Some("c"), &logs),
            PushPlan::BehindRemote { is_diverged: false }
        );
        assert_eq!(
            push_plan("d", Some("c"), &logs),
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
            [vec!["checkout", "main"], vec!["merge", "feature"]]
        );
        assert_eq!(git_steps(&merge, Some("main")), [["merge", "feature"]]);

        let rebase = DropAction::Rebase {
            branch: "feature".into(),
            onto: "main".into(),
        };
        assert_eq!(
            git_steps(&rebase, None),
            [["rebase", "--empty=drop", "main", "feature"]]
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
}
