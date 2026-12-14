//! The drop overlays and menu, and running the picked action.

use super::*;
use crate::menu::{self as rows, Tone};

/// The menu opened by a drop, until an item is picked or it's dismissed.
#[derive(Clone)]
pub(super) struct DropMenu {
    position: egui::Pos2,
    groups: Vec<MenuGroup>,
}

pub(super) fn menu_id() -> Id {
    Id::unique("drag_drop_menu")
}

pub(super) fn open_menu(ctx: &Context, groups: Vec<MenuGroup>) {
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
pub(super) fn first_call_this_pass(ctx: &Context) -> bool {
    let id = Id::unique("drag_drop_pass");
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|data| {
        let is_first = data.get_temp::<u64>(id) != Some(pass);
        data.insert_temp(id, pass);
        is_first
    })
}

pub(super) fn draw_overlays(ui: &Ui, view: &mut ViewContext) {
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
    show_menu(&ctx, view);
}

pub(super) fn show_menu(ctx: &Context, view: &mut ViewContext) {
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
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                    for (index, group) in menu.groups.iter().enumerate() {
                        if index > 0 {
                            rows::separator(ui);
                        }
                        let enabled = group.other_worktree_path.is_none();
                        let header_icon = if enabled { "" } else { fonts::TREE };
                        rows::header(ui, header_icon, &group.header());
                        for item in &group.items {
                            let icon = item.action.icon();
                            let row = rows::item(ui, icon, &item.label, enabled, Tone::Normal);
                            if row.clicked() {
                                picked = Some(item.action.clone());
                            }
                        }
                    }
                });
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

pub(super) fn run(action: &DropAction, view: &mut ViewContext) {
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
            let plan = push_plan(
                local_tip_sha,
                tip_of(remote_ref, false),
                &repo.indexed_log(),
            );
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

/// Outlines a drop target's `rect`, filled when the pointer is over the target.
pub(super) fn highlight_target(ui: &Ui, rect: Rect, is_hovered: bool) {
    let palette = theme::palette(ui);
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
