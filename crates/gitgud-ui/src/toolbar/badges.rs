//! The toolbar's head chips (linked worktree, branch) and the count bubbles on Push and Pull, as 2.x's.

use egui::{
    Align2, Color32, CornerRadius, FontId, Frame, Margin, Rect, Response, RichText, Stroke, Ui,
    vec2,
};
use gitgud_core::repos::Repo;

use crate::{fonts, theme};

const BUBBLE_HEIGHT: f32 = 15.0;
const BUBBLE_FONT_SIZE: f32 = 10.0;

/// The linked worktree git runs in, outlined, then the checked out branch or detached HEAD, filled.
pub fn head_badge(ui: &mut Ui, repo: &Repo) {
    let primary = theme::palette(ui).primary;
    if let Some(worktree_path) = &repo.active_worktree_path {
        let worktree_name = worktree_path.file_name().map_or_else(
            || worktree_path.to_string_lossy(),
            |name| name.to_string_lossy(),
        );
        let text = format!("{}  {worktree_name}", fonts::TREE);
        chip(
            ui,
            text,
            11.0,
            Color32::TRANSPARENT,
            Stroke::new(1.0, primary),
        )
        .on_hover_text(format!("Linked worktree {}", worktree_path.display()));
    }
    let head = match (repo.head_branch(), repo.head_sha()) {
        (Some(branch), _) => branch.name.clone(),
        (None, Some(sha)) => format!("{} (detached HEAD)", &sha[..sha.len().min(7)]),
        (None, None) => "No commits yet".to_string(),
    };
    let text = format!("{}  {head}", fonts::BRANCH);
    chip(ui, text, 12.0, primary.gamma_multiply(0.18), Stroke::NONE);
}

fn chip(ui: &mut Ui, text: String, size: f32, fill: Color32, stroke: Stroke) -> Response {
    let primary = theme::palette(ui).primary;
    Frame::new()
        .inner_margin(Margin::symmetric(8, 2))
        .corner_radius(10)
        .fill(fill)
        .stroke(stroke)
        .show(ui, |ui| {
            ui.label(
                RichText::new(text)
                    .size(size)
                    .color(primary)
                    .family(egui::FontFamily::Name(fonts::SEMIBOLD.into())),
            );
        })
        .response
}

/// A notification bubble with `count` on `button`'s top right corner; none for 0.
pub fn count_bubble(ui: &Ui, button: &Response, count: u32) {
    if count == 0 {
        return;
    }
    let palette = theme::palette(ui);
    let text = if count > 99 {
        "99+".to_string()
    } else {
        count.to_string()
    };
    let font = FontId::proportional(BUBBLE_FONT_SIZE);
    let galley = ui
        .painter()
        .layout_no_wrap(text, font, palette.primary_text);
    let width = (galley.size().x + 8.0).max(BUBBLE_HEIGHT);
    let center = button.rect.right_top() + vec2(-2.0, 2.0);
    let bubble = Rect::from_center_size(center, vec2(width, BUBBLE_HEIGHT));
    // Past the button's corner, so not clipped to it.
    let painter = ui.painter().with_clip_rect(bubble.expand(1.0));
    painter.rect_filled(bubble, CornerRadius::same(8), palette.primary);
    let text_pos = Align2::CENTER_CENTER
        .anchor_size(bubble.center(), galley.size())
        .min;
    painter.galley(text_pos, galley, palette.primary_text);
}
