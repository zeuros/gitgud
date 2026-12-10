//! Picking the commit to fixup with the staged changes, started from the commit form: a banner over the log, a
//! crosshair on its rows; a click squashes the staged changes into the commit, Esc cancels.

use egui::{Align2, Color32, CursorIcon, Key, Modifiers, Order, Rect, RichText};
use gitgud_core::rebase_plan;
use gitgud_core::repos::Repo;
use gitgud_git::commit::{Commit, short};

use super::menu::is_on_head_history;
use crate::app::ViewContext;
use crate::dialogs::Dialog;
use crate::dialogs::git_job::GitJob;
use crate::theme::Palette;

const WRENCH: &str = "\u{f0ad}";
const BANNER_LABEL: &str = "Click a commit to fixup the staged changes into it";
const BANNER_TEXT_COLOR: Color32 = Color32::from_rgb(0x1a, 0x1a, 0x1a);

pub(super) fn is_picking(repo: &Repo, view: &ViewContext) -> bool {
    view.fixup_picking_repo_id.as_ref() == Some(&repo.id)
}

/// A commit takes a fixup when it's on HEAD's history and isn't a merge.
pub(super) fn is_fixup_target(repo: &Repo, commit: &Commit) -> bool {
    commit.parent_shas.len() <= 1 && is_on_head_history(repo, &commit.sha)
}

/// The banner over the top of `log_rect`, the crosshair while hovering it; Esc cancels the picking.
pub(super) fn show_banner(
    ui: &egui::Ui,
    log_rect: Rect,
    palette: &Palette,
    view: &mut ViewContext,
) {
    if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
        *view.fixup_picking_repo_id = None;
        return;
    }
    if ui.rect_contains_pointer(log_rect) {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
    }
    egui::Area::new(egui::Id::unique("fixup_banner"))
        .order(Order::Foreground)
        .interactable(false)
        .pivot(Align2::CENTER_TOP)
        .fixed_pos(log_rect.center_top())
        .show(ui.ctx(), |ui| {
            egui::Frame::new()
                .fill(palette.warning)
                .corner_radius(egui::CornerRadius {
                    sw: 6,
                    se: 6,
                    ..Default::default()
                })
                .inner_margin(egui::Margin::symmetric(16, 5))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(WRENCH).color(BANNER_TEXT_COLOR));
                        ui.label(
                            RichText::new(BANNER_LABEL)
                                .strong()
                                .color(BANNER_TEXT_COLOR),
                        );
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new("Esc to cancel")
                                .small()
                                .color(BANNER_TEXT_COLOR),
                        );
                    });
                });
        });
}

/// Squashes the staged changes into `commit` when it takes a fixup, ending the picking.
pub(super) fn pick(ctx: &egui::Context, repo: &Repo, commit: &Commit, view: &mut ViewContext) {
    if !is_fixup_target(repo, commit) {
        return;
    }
    *view.fixup_picking_repo_id = None;
    let git = repo.git();
    let history = view.history.clone();
    let sha = commit.sha.clone();
    let job = GitJob::start(
        ctx,
        "Squashing the fixup…",
        format!(
            "Fixup squashed into {}: {}",
            short(&commit.sha),
            commit.summary
        ),
        "Fixup failed",
        move || {
            let sequence_editor = rebase_plan::sequence_editor()?;
            rebase_plan::fixup(&git, &history, &sequence_editor, &sha)
        },
    );
    view.open_dialog(Dialog::GitJob {
        title: format!("Fixup {}", short(&commit.sha)),
        job,
    });
}

#[cfg(test)]
mod tests;
