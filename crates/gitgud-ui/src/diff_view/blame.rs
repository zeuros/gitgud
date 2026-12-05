//! Who last changed each line of the selected file.

use egui::{Align2, Color32, CursorIcon, FontId, Rect, RichText, Sense, pos2, vec2};
use gitgud_core::repos::{Action, Repo};
use gitgud_git::commit::{FileStatus, short};
use gitgud_git::file_history::{Blame, BlameCommit, blame, starts_blame_block};
use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::app::ViewContext;
use crate::commit_section::SelectedFile;
use crate::loader::Loader;
use crate::theme;
use crate::toasts::Toast;

const AUTHOR_WIDTH: usize = 14;
/// `abc123 2026-01-31 Author name   ` in front of the line number.
const LABEL_WIDTH: usize = 6 + 1 + 10 + 1 + AUTHOR_WIDTH + 1;
const TAB_SPACES: &str = "    ";
const GUTTER_PADDING: f32 = 6.0;
/// How opaque the gutter of the newest and oldest commits is.
const NEWEST_ALPHA: f32 = 0.45;
const OLDEST_ALPHA: f32 = 0.06;

#[derive(Default)]
pub struct BlameView {
    blame: Loader<Blame>,
    /// The commit of the line under the pointer, from the last frame.
    hovered_sha: Option<String>,
}

/// What to blame: the path and revision. A deleted file is blamed as it was before;
/// working-tree files as they are on disk.
fn blame_target(file: &SelectedFile) -> (&str, Option<String>) {
    match file {
        SelectedFile::WorkingTree { path, .. } => (path, None),
        SelectedFile::Committed(file) if file.status == FileStatus::Deleted => {
            (&file.path, Some(format!("{}^", file.commitish)))
        }
        SelectedFile::Committed(file) => (&file.path, Some(file.commitish.clone())),
    }
}

pub(super) fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn iso_date(date_seconds: i64) -> String {
    Timestamp::from_second(date_seconds)
        .map(|timestamp| {
            timestamp
                .to_zoned_datetime(TimeZone::system())
                .strftime("%Y-%m-%d")
                .to_string()
        })
        .unwrap_or_default()
}

/// The gutter's label at the start of a block, padded to `LABEL_WIDTH`.
fn blame_label(commit: &BlameCommit, date: &str) -> String {
    let label = if commit.committed {
        let author: String = commit.author.chars().take(AUTHOR_WIDTH).collect();
        format!("{} {date} {author}", short(&commit.sha))
    } else {
        "Not committed yet".to_string()
    };
    format!("{label:<LABEL_WIDTH$}")
}

/// Where `date_seconds` falls between the oldest and newest commits: 0 for the oldest, 1 for the newest.
fn age_fraction(date_seconds: i64, (oldest, newest): (i64, i64)) -> f32 {
    if newest <= oldest {
        return 1.0;
    }
    (date_seconds - oldest) as f32 / (newest - oldest) as f32
}

/// The dates of the oldest and newest committed lines.
fn date_range(blame: &Blame) -> (i64, i64) {
    let dates = blame
        .commits
        .values()
        .filter(|commit| commit.committed)
        .map(|commit| commit.date_seconds);
    let oldest = dates.clone().min().unwrap_or_default();
    (oldest, dates.max().unwrap_or_default())
}

/// Newer commits get a stronger tint; lines not committed yet the warning color.
fn gutter_color(commit: &BlameCommit, range: (i64, i64), palette: &theme::Palette) -> Color32 {
    if !commit.committed {
        return palette.warning.gamma_multiply(NEWEST_ALPHA);
    }
    let fraction = age_fraction(commit.date_seconds, range);
    palette
        .primary
        .gamma_multiply(OLDEST_ALPHA + (NEWEST_ALPHA - OLDEST_ALPHA) * fraction)
}

fn load(ctx: &egui::Context, state: &mut BlameView, repo: &Repo, file: &SelectedFile) {
    let (path, revision) = blame_target(file);
    let working_tree_revision = match file {
        SelectedFile::WorkingTree { .. } => repo.revision().to_string(),
        SelectedFile::Committed(_) => String::new(),
    };
    let key = format!(
        "{}\0{path}\0{}\0{working_tree_revision}",
        repo.cwd().display(),
        revision.as_deref().unwrap_or_default(),
    );
    if state.blame.is_for(&key) {
        return;
    }
    let git = repo.git();
    let path = path.to_string();
    state.blame.load(ctx, key, move || {
        blame(&git, &path, revision.as_deref()).map_err(|error| error.to_string())
    });
}

pub fn show(ui: &mut egui::Ui, state: &mut BlameView, view: &mut ViewContext, file: &SelectedFile) {
    let repos = view.repos;
    let Some(repo) = repos.current() else {
        return;
    };
    load(ui.ctx(), state, repo, file);
    let palette = theme::palette(ui);
    let (path, _) = blame_target(file);

    let blame = match state.blame.result() {
        None => {
            ui.add(egui::Spinner::new());
            return;
        }
        Some(Err(error)) => {
            ui.label(
                RichText::new(format!(
                    "{} can't be blamed: git doesn't track it there",
                    file_name(path)
                ))
                .color(palette.warning),
            );
            ui.weak(error);
            return;
        }
        Some(Ok(blame)) => blame,
    };

    ui.horizontal(|ui| {
        ui.strong(format!("Blame of {}", file_name(path)));
        let hovered = state
            .hovered_sha
            .as_ref()
            .and_then(|sha| blame.commits.get(sha));
        if let Some(commit) = hovered {
            let text = if commit.committed {
                format!(
                    "{} {} — {}, {}",
                    short(&commit.sha),
                    commit.summary,
                    commit.author,
                    iso_date(commit.date_seconds)
                )
            } else {
                "Not committed yet".to_string()
            };
            ui.add(egui::Label::new(RichText::new(text).color(palette.text_muted)).truncate());
        }
    });
    ui.separator();

    let clicked = show_lines(ui, blame, &mut state.hovered_sha, palette);
    if let Some(sha) = clicked {
        select_in_log(view, repo, sha);
    }
}

/// Selects the commit in the log, or tells it isn't loaded there.
pub(super) fn select_in_log(view: &mut ViewContext, repo: &Repo, sha: String) {
    if repo.log_index_of(&sha).is_some() {
        view.act(Action::SelectCommits(vec![sha]));
    } else {
        view.toasts.push(Toast::info(format!(
            "{} isn't in the log shown",
            short(&sha)
        )));
    }
}

/// Draws the lines with their gutter; returns the committed commit whose gutter was clicked.
fn show_lines(
    ui: &mut egui::Ui,
    blame: &Blame,
    hovered_sha: &mut Option<String>,
    palette: &theme::Palette,
) -> Option<String> {
    let font = FontId::monospace(theme::BODY_SIZE - 1.0);
    let char_width = ui
        .painter()
        .layout_no_wrap("0".into(), font.clone(), palette.text)
        .size()
        .x;
    let row_height = ui
        .text_style_height(&egui::TextStyle::Monospace)
        .max(font.size + 4.0);
    let digits = blame.lines.len().to_string().len();
    let gutter_width = (LABEL_WIDTH + digits) as f32 * char_width + 2.0 * GUTTER_PADDING;
    let longest_line_chars = blame
        .lines
        .iter()
        .map(|line| line.text.replace('\t', TAB_SPACES).chars().count())
        .max()
        .unwrap_or_default();
    let row_width = gutter_width + GUTTER_PADDING + longest_line_chars as f32 * char_width;
    let range = date_range(blame);
    let mut clicked = None;
    let mut hovered = None;

    egui::ScrollArea::both().auto_shrink(false).show_rows(
        ui,
        row_height,
        blame.lines.len(),
        |ui, rows| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for index in rows {
                let line = &blame.lines[index];
                let Some(commit) = blame.commits.get(&line.sha) else {
                    continue;
                };
                let width = row_width.max(ui.available_width());
                let (row_rect, row_response) =
                    ui.allocate_exact_size(vec2(width, row_height), Sense::hover());
                let gutter_rect = Rect::from_min_size(row_rect.min, vec2(gutter_width, row_height));
                let gutter_response = ui
                    .interact(
                        gutter_rect,
                        ui.scope_id().with(("blame-gutter", index)),
                        Sense::click(),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand);
                let painter = ui.painter();

                painter.rect_filled(gutter_rect, 0.0, gutter_color(commit, range, palette));
                if starts_blame_block(blame, index) {
                    if index > 0 {
                        painter.hline(row_rect.x_range(), row_rect.top(), (1.0, palette.separator));
                    }
                    painter.text(
                        pos2(gutter_rect.left() + GUTTER_PADDING, row_rect.center().y),
                        Align2::LEFT_CENTER,
                        blame_label(commit, &iso_date(commit.date_seconds)),
                        font.clone(),
                        palette.text_muted,
                    );
                }
                painter.text(
                    pos2(gutter_rect.right() - GUTTER_PADDING, row_rect.center().y),
                    Align2::RIGHT_CENTER,
                    (index + 1).to_string(),
                    font.clone(),
                    palette.text_muted,
                );
                painter.text(
                    pos2(gutter_rect.right() + GUTTER_PADDING, row_rect.center().y),
                    Align2::LEFT_CENTER,
                    line.text.replace('\t', TAB_SPACES),
                    font.clone(),
                    palette.text,
                );

                if row_response.hovered() || gutter_response.hovered() {
                    hovered = Some(line.sha.clone());
                }
                if gutter_response.clicked() && commit.committed {
                    clicked = Some(line.sha.clone());
                }
            }
        },
    );

    *hovered_sha = hovered;
    clicked
}

#[cfg(test)]
mod tests {
    use gitgud_git::commit::CommittedFileChange;

    use super::*;
    use crate::commit_section::FileList;

    fn committed(status: FileStatus) -> SelectedFile {
        SelectedFile::Committed(CommittedFileChange {
            path: "src/a.rs".into(),
            status,
            commitish: "abc".into(),
            base_commitish: None,
        })
    }

    #[test]
    fn blames_a_deleted_file_as_it_was_before() {
        assert_eq!(
            blame_target(&committed(FileStatus::Deleted)),
            ("src/a.rs", Some("abc^".to_string()))
        );
        assert_eq!(
            blame_target(&committed(FileStatus::Modified)),
            ("src/a.rs", Some("abc".to_string()))
        );
    }

    #[test]
    fn blames_working_tree_files_on_disk() {
        let file = SelectedFile::WorkingTree {
            path: "b.txt".into(),
            list: FileList::Unstaged,
        };
        assert_eq!(blame_target(&file), ("b.txt", None));
    }

    #[test]
    fn labels_are_padded_and_cut() {
        let commit = BlameCommit {
            sha: "0123456789abcdef".into(),
            author: "A very long author name".into(),
            committed: true,
            ..BlameCommit::default()
        };
        let label = blame_label(&commit, "2026-01-31");
        assert_eq!(label, "012345 2026-01-31 A very long au ");
        assert_eq!(label.len(), LABEL_WIDTH);

        let uncommitted = blame_label(&BlameCommit::default(), "");
        assert!(uncommitted.starts_with("Not committed yet"));
        assert_eq!(uncommitted.len(), LABEL_WIDTH);
    }

    #[test]
    fn ages_go_from_oldest_to_newest() {
        assert_eq!(age_fraction(100, (100, 300)), 0.0);
        assert_eq!(age_fraction(200, (100, 300)), 0.5);
        assert_eq!(age_fraction(300, (100, 300)), 1.0);
        assert_eq!(age_fraction(100, (100, 100)), 1.0);
    }
}
