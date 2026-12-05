//! The commits that changed the selected file.

use egui::{RichText, Sense};
use gitgud_core::repos::Repo;
use gitgud_git::commit::{FileStatus, short};
use gitgud_git::file_history::{FileHistoryEntry, file_history};
use jiff::Timestamp;
use jiff::tz::TimeZone;

use super::blame::{file_name, select_in_log};
use crate::app::ViewContext;
use crate::commit_section::SelectedFile;
use crate::loader::Loader;
use crate::theme;

const ENTRY_PADDING: f32 = 6.0;

#[derive(Default)]
pub struct FileHistoryView {
    history: Loader<Vec<FileHistoryEntry>>,
    /// The repository and path the history was loaded for.
    loaded_file_key: String,
}

/// The revision the history starts from: the commit shown, or HEAD for working-tree files.
fn history_revision(file: &SelectedFile, head_sha: Option<&str>) -> String {
    match file {
        SelectedFile::Committed(file) => file.commitish.clone(),
        SelectedFile::WorkingTree { .. } => head_sha.unwrap_or("HEAD").to_string(),
    }
}

fn file_path(file: &SelectedFile) -> &str {
    match file {
        SelectedFile::Committed(file) => &file.path,
        SelectedFile::WorkingTree { path, .. } => path,
    }
}

/// Whether the entry is the revision the diff shows.
fn is_shown(entry: &FileHistoryEntry, file: &SelectedFile) -> bool {
    matches!(file, SelectedFile::Committed(file)
        if file.commitish == entry.sha && file.base_commitish.is_none())
}

/// `Jan 31, 2026`.
fn medium_date(date_seconds: i64) -> String {
    Timestamp::from_second(date_seconds)
        .map(|timestamp| {
            timestamp
                .to_zoned_datetime(TimeZone::system())
                .strftime("%b %-d, %Y")
                .to_string()
        })
        .unwrap_or_default()
}

/// Loads the file's history, kept while browsing the revisions it lists.
fn load(ctx: &egui::Context, state: &mut FileHistoryView, repo: &Repo, file: &SelectedFile) {
    let path = file_path(file);
    let revision = history_revision(file, repo.head_sha());
    let file_key = format!("{}\0{path}", repo.cwd().display());
    let key = format!("{file_key}\0{revision}");
    if state.history.is_for(&key) {
        return;
    }
    let lists_revision = state.loaded_file_key == file_key
        && matches!(state.history.result(), Some(Ok(entries))
            if entries.iter().any(|entry| entry.sha == revision));
    if lists_revision {
        return;
    }
    let git = repo.git();
    let path = path.to_string();
    state.loaded_file_key = file_key;
    state.history.load(ctx, key, move || {
        file_history(&git, &path, &revision).map_err(|error| error.to_string())
    });
}

pub fn show(
    ui: &mut egui::Ui,
    state: &mut FileHistoryView,
    view: &mut ViewContext,
    file: &SelectedFile,
) {
    let repos = view.repos;
    let Some(repo) = repos.current() else {
        return;
    };
    load(ui.ctx(), state, repo, file);
    let palette = theme::palette(ui);

    ui.strong(format!("History of {}", file_name(file_path(file))));
    ui.separator();
    let entries = match state.history.result() {
        None => {
            ui.add(egui::Spinner::new());
            return;
        }
        Some(Err(error)) => {
            ui.label(RichText::new(error).color(palette.danger));
            return;
        }
        Some(Ok(entries)) => entries,
    };
    if entries.is_empty() {
        ui.vertical_centered(|ui| ui.weak("No commit changed this file"));
        return;
    }

    let mut clicked = None;
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            for entry in entries {
                if show_entry(ui, entry, is_shown(entry, file), palette).clicked() {
                    clicked = Some(entry.sha.clone());
                }
            }
        });
    if let Some(sha) = clicked {
        select_in_log(view, repo, sha);
    }
}

fn show_entry(
    ui: &mut egui::Ui,
    entry: &FileHistoryEntry,
    shown: bool,
    palette: &theme::Palette,
) -> egui::Response {
    let background_shape = ui.painter().add(egui::Shape::Noop);
    let frame = egui::Frame::new()
        .inner_margin(ENTRY_PADDING)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.add(
                egui::Label::new(RichText::new(&entry.summary).color(palette.text_strong))
                    .truncate(),
            );
            ui.horizontal(|ui| {
                let muted = |text: String| RichText::new(text).small().color(palette.text_muted);
                ui.add(egui::Label::new(muted(entry.author.clone())).truncate());
                ui.label(muted(medium_date(entry.date_seconds)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(muted(short(&entry.sha).to_string()).monospace());
                });
            });
            if let FileStatus::Renamed { .. } = entry.status {
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("Renamed to {}", file_name(&entry.path)))
                            .small()
                            .color(palette.text_muted),
                    )
                    .truncate(),
                )
                .on_hover_text(&entry.path);
            }
        });
    let rect = frame.response.rect;
    let response = ui
        .interact(
            rect,
            ui.scope_id().with(("file-history", &entry.sha)),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let background = if shown {
        Some(palette.row_selected)
    } else if response.hovered() {
        Some(palette.row_hover)
    } else {
        None
    };
    if let Some(color) = background {
        ui.painter()
            .set(background_shape, egui::Shape::rect_filled(rect, 0.0, color));
    }
    ui.painter()
        .hline(rect.x_range(), rect.bottom(), (1.0, palette.separator));
    response
}

#[cfg(test)]
mod tests {
    use gitgud_git::commit::CommittedFileChange;

    use super::*;
    use crate::commit_section::FileList;

    fn committed(commitish: &str, base_commitish: Option<&str>) -> SelectedFile {
        SelectedFile::Committed(CommittedFileChange {
            path: "a.txt".into(),
            status: FileStatus::Modified,
            commitish: commitish.into(),
            base_commitish: base_commitish.map(str::to_string),
        })
    }

    fn entry(sha: &str) -> FileHistoryEntry {
        FileHistoryEntry {
            sha: sha.into(),
            author: "Ann".into(),
            date_seconds: 0,
            summary: "Change".into(),
            path: "a.txt".into(),
            status: FileStatus::Modified,
        }
    }

    #[test]
    fn starts_from_the_commit_shown_or_head() {
        assert_eq!(
            history_revision(&committed("abc", None), Some("head")),
            "abc"
        );
        let working_tree = SelectedFile::WorkingTree {
            path: "a.txt".into(),
            list: FileList::Unstaged,
        };
        assert_eq!(history_revision(&working_tree, Some("head")), "head");
        assert_eq!(history_revision(&working_tree, None), "HEAD");
    }

    #[test]
    fn marks_the_revision_shown_but_not_a_range() {
        assert!(is_shown(&entry("abc"), &committed("abc", None)));
        assert!(!is_shown(&entry("abc"), &committed("abc", Some("def"))));
        assert!(!is_shown(&entry("abc"), &committed("def", None)));
    }
}
