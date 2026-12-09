//! The toolbar's head chips (linked worktree, branch) and the count bubbles on Push and Pull, as 2.x's.

use egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Rect, Response, Sense, Stroke, StrokeKind,
    Ui, Vec2, pos2, vec2,
};
use gitgud_core::repos::Repo;

use crate::{fonts, theme};

const BUBBLE_HEIGHT: f32 = 15.0;
const BUBBLE_FONT_SIZE: f32 = 10.0;
const CHIP_PADDING: Vec2 = vec2(6.0, 1.0);
const CHIP_GAP: f32 = 4.0;
const OUTLINE_OFFSETS: [(f32, f32); 8] = [
    (-1.0, -1.0),
    (0.0, -1.0),
    (1.0, -1.0),
    (-1.0, 0.0),
    (1.0, 0.0),
    (-1.0, 1.0),
    (0.0, 1.0),
    (1.0, 1.0),
];

/// The linked worktree git runs in, outlined, then the checked out branch or detached HEAD, filled.
pub fn head_badge(ui: &mut Ui, repo: &Repo) {
    let palette = theme::palette(ui);
    if let Some(worktree_path) = &repo.active_worktree_path {
        let worktree_name = worktree_path.file_name().map_or_else(
            || worktree_path.to_string_lossy(),
            |name| name.to_string_lossy(),
        );
        let icon = Icon::Hollow(palette.chrome);
        let response = chip(
            ui,
            icon,
            &worktree_name,
            12.0,
            Color32::TRANSPARENT,
            Stroke::new(1.0, palette.primary),
        );
        name(&response, format!("Linked worktree {worktree_name}"));
        response.on_hover_text(format!("Linked worktree {}", worktree_path.display()));
    }
    let head = match (repo.head_branch(), repo.head_sha()) {
        (Some(branch), _) => branch.name.clone(),
        (None, Some(sha)) => format!("{} (detached HEAD)", &sha[..sha.len().min(7)]),
        (None, None) => "No commits yet".to_string(),
    };
    let fill = palette.primary.gamma_multiply(0.18);
    let response = chip(ui, Icon::Branch, &head, 13.0, fill, Stroke::NONE);
    name(&response, format!("On {head}"));
}

/// What a screen reader says of a chip.
fn name(response: &Response, label: String) {
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &label));
}

enum Icon {
    Branch,
    /// The tree, outlined over this fill, as Font Awesome 4 has no outlined tree.
    Hollow(Color32),
}

/// A pill as tall as its text: the icon, then `text`, in the primary color.
fn chip(ui: &mut Ui, icon: Icon, text: &str, size: f32, fill: Color32, stroke: Stroke) -> Response {
    let primary = theme::palette(ui).primary;
    let semibold = FontId::new(size, FontFamily::Name(fonts::SEMIBOLD.into()));
    let painter = ui.painter();
    let (glyph, icon_size) = match icon {
        Icon::Branch => (fonts::BRANCH, size),
        Icon::Hollow(_) => (fonts::TREE, size * 0.8),
    };
    let icon_galley =
        painter.layout_no_wrap(glyph.into(), FontId::proportional(icon_size), primary);
    let text_galley = painter.layout_no_wrap(text.into(), semibold, primary);
    let icon_width = icon_galley.size().x;
    let height = text_galley.size().y + 2.0 * CHIP_PADDING.y;
    let width = 2.0 * CHIP_PADDING.x + icon_width + CHIP_GAP + text_galley.size().x;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter();
    painter.rect(
        rect,
        CornerRadius::same(10),
        fill,
        stroke,
        StrokeKind::Inside,
    );
    let icon_pos = Align2::LEFT_CENTER
        .anchor_size(
            rect.left_center() + vec2(CHIP_PADDING.x, 0.0),
            icon_galley.size(),
        )
        .min;
    if let Icon::Hollow(inner) = icon {
        // The glyph shifted 1px each way, then covered by itself in the fill: a 1px outline.
        for (x, y) in OUTLINE_OFFSETS {
            painter.galley(icon_pos + vec2(x, y), icon_galley.clone(), primary);
        }
        painter.galley_with_override_text_color(icon_pos, icon_galley, inner);
    } else {
        painter.galley(icon_pos, icon_galley, primary);
    }
    let text_left = rect.left() + CHIP_PADDING.x + icon_width + CHIP_GAP;
    let text_pos = Align2::LEFT_CENTER
        .anchor_size(pos2(text_left, rect.center().y), text_galley.size())
        .min;
    painter.galley(text_pos, text_galley, primary);
    response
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
