//! The branch and tag chips of a log row: the first one in the cell with a +N badge, all of them stacked downwards
//! while the cell is hovered.

use egui::{
    Align2, Color32, CornerRadius, FontId, LayerId, Order, Painter, Rect, Stroke, StrokeKind, pos2,
    vec2,
};
use gitgud_core::repos::Repo;
use gitgud_git::branch::{LocalAndRemoteBranch, normalized_branch_name};
use gitgud_git::tag::LocalAndRemoteTag;

use crate::theme::Palette;

const CHECK: &str = "\u{f00c}";
const LAPTOP: &str = "\u{f109}";
const GITHUB: &str = "\u{f09b}";
const TREE: &str = "\u{f1bb}";
const UNLINK: &str = "\u{f127}";
const TAG: &str = "\u{f02b}";

const CHIP_HEIGHT: f32 = 22.0;
/// Between the tops of two stacked chips.
const STACK_STEP: f32 = 26.0;
const MARGIN_LEFT: f32 = 6.0;
/// Room kept on the chip's right for the +N badge.
const BADGE_WIDTH: f32 = 30.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Chip<'a> {
    DetachedHead,
    Branch(LocalAndRemoteBranch<'a>),
    Tag(&'a LocalAndRemoteTag),
}

/// The chips of the commit `sha`: the detached HEAD, the branches, then the tags.
pub fn chips_at<'a>(repo: &'a Repo, sha: &str) -> Vec<Chip<'a>> {
    let detached_head = repo.data().detached_head_sha.as_deref() == Some(sha);
    let tags = repo.tags_by_sha_and_name().get(sha).into_iter().flatten();
    detached_head
        .then_some(Chip::DetachedHead)
        .into_iter()
        .chain(repo.branch_pairs_at(sha).into_iter().map(Chip::Branch))
        .chain(tags.map(Chip::Tag))
        .collect()
}

/// A chip's text, its icons around the name: checked out, then where the branch is (another worktree, local, remote).
pub fn chip_text(chip: &Chip, other_worktree_of: impl Fn(&str) -> bool) -> String {
    match chip {
        Chip::DetachedHead => format!("{CHECK} HEAD (detached) {UNLINK}"),
        Chip::Branch(pair) => {
            let Some(branch) = pair.local_branch.or(pair.remote_branch) else {
                return String::new();
            };
            let mut text = String::new();
            if pair.local_branch.is_some_and(|local| local.is_head_pointed) {
                text.push_str(CHECK);
                text.push(' ');
            }
            text.push_str(normalized_branch_name(&branch.name));
            if pair
                .local_branch
                .is_some_and(|local| other_worktree_of(&local.name))
            {
                text.push(' ');
                text.push_str(TREE);
            }
            if pair.local_branch.is_some() {
                text.push(' ');
                text.push_str(LAPTOP);
            }
            if pair.remote_branch.is_some() {
                text.push(' ');
                text.push_str(GITHUB);
            }
            text
        }
        Chip::Tag(tag) => {
            let mut text = format!("{TAG} {}", tag.name);
            if tag.local.is_some() {
                text.push(' ');
                text.push_str(LAPTOP);
            }
            if tag.remote.is_some() {
                text.push(' ');
                text.push_str(GITHUB);
            }
            text
        }
    }
}

/// Draws the chips of a row in `cell`, colored like the commit's lane; all of them while `hovered`.
pub fn draw(
    ui: &egui::Ui,
    cell: Rect,
    chips: &[Chip],
    repo: &Repo,
    lane_color: Color32,
    palette: &Palette,
    hovered: bool,
) {
    let Some(first) = chips.first() else { return };
    let other_worktree_of = |name: &str| repo.other_worktree_of(name).is_some();
    let chip_width = (cell.width() - MARGIN_LEFT - BADGE_WIDTH).max(40.0);
    let chip_rect = |index: usize| {
        Rect::from_min_size(
            pos2(
                cell.left() + MARGIN_LEFT,
                cell.center().y - CHIP_HEIGHT / 2.0 + index as f32 * STACK_STEP,
            ),
            vec2(chip_width, CHIP_HEIGHT),
        )
    };

    let painter = ui.painter().with_clip_rect(cell.intersect(ui.clip_rect()));
    draw_chip(
        &painter,
        chip_rect(0),
        &chip_text(first, other_worktree_of),
        lane_color,
        palette,
    );
    if chips.len() > 1 {
        let badge_center = pos2(chip_rect(0).right() + BADGE_WIDTH / 2.0, cell.center().y);
        painter.text(
            badge_center,
            Align2::CENTER_CENTER,
            format!("+{}", chips.len() - 1),
            FontId::proportional(12.0),
            palette.text_strong,
        );
    }

    if hovered && chips.len() > 1 {
        let layer = LayerId::new(Order::Tooltip, ui.make_persistent_id("log_chips"));
        let stack_painter = ui.ctx().layer_painter(layer);
        for (index, chip) in chips.iter().enumerate().skip(1) {
            let rect = chip_rect(index);
            stack_painter.rect_filled(rect.expand(2.0), CornerRadius::same(4), palette.surface);
            draw_chip(
                &stack_painter,
                rect,
                &chip_text(chip, other_worktree_of),
                lane_color,
                palette,
            );
        }
    }
}

fn draw_chip(painter: &Painter, rect: Rect, text: &str, lane_color: Color32, palette: &Palette) {
    let radius = CornerRadius::same(3);
    painter.rect(
        rect,
        radius,
        lane_color.gamma_multiply(0.35),
        Stroke::new(1.0, lane_color),
        StrokeKind::Inside,
    );
    let text_painter = painter.with_clip_rect(rect.shrink(1.0).intersect(painter.clip_rect()));
    text_painter.text(
        pos2(rect.left() + 5.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(13.0),
        palette.text_strong,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitgud_git::branch::{Branch, BranchType};

    fn branch(name: &str, branch_type: BranchType, is_head_pointed: bool) -> Branch {
        Branch {
            name: name.to_string(),
            upstream: None,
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
}
