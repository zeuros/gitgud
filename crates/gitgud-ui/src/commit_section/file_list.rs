//! File rows: a status icon, the folder muted then the file name, and a button shown on hover.

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind, vec2};
use gitgud_git::commit::{CommittedFileChange, FileStatus};
use gitgud_git::status::FileStatusKind;

use crate::theme;

pub const ROW_HEIGHT: f32 = 24.0;
const ICON_WIDTH: f32 = 22.0;
const BUTTON_WIDTH: f32 = 96.0;

/// A Font Awesome glyph and its color, as 2.x shows each status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatusIcon {
    pub glyph: &'static str,
    pub color: Color32,
}

const NEW: StatusIcon = StatusIcon {
    glyph: "\u{f067}",
    color: Color32::from_rgb(0x20, 0xe8, 0x8e),
};
const MODIFIED: StatusIcon = StatusIcon {
    glyph: "\u{f040}",
    color: Color32::from_rgb(0x26, 0xbe, 0xec),
};
const DELETED: StatusIcon = StatusIcon {
    glyph: "\u{f1f8}",
    color: Color32::from_rgb(0xe8, 0x20, 0x6d),
};
const COPIED: StatusIcon = StatusIcon {
    glyph: "\u{f24d}",
    color: Color32::from_rgb(0x7a, 0x20, 0xe8),
};
const RENAMED: StatusIcon = StatusIcon {
    glyph: "\u{f061}",
    color: Color32::from_rgb(0xe1, 0xe8, 0x20),
};
const CONFLICTED: StatusIcon = StatusIcon {
    glyph: "\u{f071}",
    color: Color32::from_rgb(0xe8, 0x7a, 0x20),
};
const UNCHANGED: StatusIcon = StatusIcon {
    glyph: "\u{f058}",
    color: Color32::from_rgb(0xaa, 0xaa, 0xaa),
};
const IGNORED: StatusIcon = StatusIcon {
    glyph: "\u{f05e}",
    color: Color32::from_rgb(0x66, 0x66, 0x66),
};
const UPDATED_BUT_UNMERGED: StatusIcon = StatusIcon {
    glyph: "\u{f126}",
    color: Color32::from_rgb(0xf3, 0x9c, 0x12),
};

pub fn working_tree_icon(kind: FileStatusKind) -> StatusIcon {
    match kind {
        // An untracked file is shown as a new file.
        FileStatusKind::New | FileStatusKind::Untracked => NEW,
        FileStatusKind::Modified => MODIFIED,
        FileStatusKind::Deleted => DELETED,
        FileStatusKind::Copied => COPIED,
        FileStatusKind::Renamed => RENAMED,
        FileStatusKind::Unchanged => UNCHANGED,
        FileStatusKind::Conflicted => CONFLICTED,
        FileStatusKind::Ignored => IGNORED,
        FileStatusKind::UpdatedButUnmerged => UPDATED_BUT_UNMERGED,
    }
}

pub fn committed_icon(status: &FileStatus) -> StatusIcon {
    match status {
        FileStatus::New => NEW,
        FileStatus::Modified => MODIFIED,
        FileStatus::Deleted => DELETED,
        FileStatus::Renamed { .. } => RENAMED,
        FileStatus::Copied { .. } => COPIED,
    }
}

/// `src/app/main.rs` gives `("src/app", "main.rs")`.
pub fn split_path(path: &str) -> (&str, &str) {
    path.rsplit_once('/').unwrap_or(("", path))
}

/// What the user did on a row.
#[derive(Default)]
pub struct RowResponse {
    pub clicked: bool,
    pub button_clicked: bool,
}

/// One file row filling the width; `button` is shown while the row is hovered.
pub fn file_row(
    ui: &mut egui::Ui,
    path: &str,
    old_path: Option<&str>,
    icon: StatusIcon,
    is_selected: bool,
    button: Option<&str>,
) -> RowResponse {
    let palette = theme::palette(ui);
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    let is_hovered = ui.rect_contains_pointer(rect);
    let painter = ui.painter_at(rect);
    let fill = if is_selected {
        palette.row_selected
    } else if is_hovered {
        palette.row_hover
    } else {
        Color32::TRANSPARENT
    };
    painter.rect(rect, 4.0, fill, Stroke::NONE, StrokeKind::Inside);
    painter.text(
        rect.left_center() + vec2(ICON_WIDTH / 2.0, 0.0),
        Align2::CENTER_CENTER,
        icon.glyph,
        FontId::proportional(12.0),
        icon.color,
    );

    let button_width = if is_hovered && button.is_some() {
        BUTTON_WIDTH
    } else {
        0.0
    };
    let text_left = rect.left() + ICON_WIDTH + 2.0;
    let text_width = (rect.right() - text_left - button_width - 4.0).max(0.0);
    let (folder, file_name) = split_path(path);
    let font = egui::TextStyle::Body.resolve(ui.style());
    let name = if folder.is_empty() {
        file_name.to_string()
    } else {
        format!("/{file_name}")
    };
    let name_galley = painter.layout_no_wrap(name, font.clone(), palette.text_strong);
    // The folder shrinks first, keeping the file name whole.
    let folder_width = (text_width - name_galley.size().x).max(0.0);
    let mut folder_job = LayoutJob::single_section(
        folder.to_string(),
        TextFormat::simple(font, palette.text_muted),
    );
    folder_job.wrap = TextWrapping::truncate_at_width(folder_width);
    let folder_galley = painter.layout_job(folder_job);
    let text_top = rect.center().y - name_galley.size().y / 2.0;
    let folder_shown_width = if folder.is_empty() {
        0.0
    } else {
        folder_galley.size().x
    };
    painter.galley(
        egui::pos2(text_left, text_top),
        folder_galley,
        palette.text_muted,
    );
    painter
        .with_clip_rect(Rect::from_min_size(
            egui::pos2(text_left, rect.top()),
            vec2(text_width, ROW_HEIGHT),
        ))
        .galley(
            egui::pos2(text_left + folder_shown_width, text_top),
            name_galley,
            palette.text_strong,
        );

    let mut row = RowResponse {
        clicked: response.clicked(),
        button_clicked: false,
    };
    if let Some(label) = button.filter(|_| is_hovered) {
        let button_rect = Rect::from_min_max(
            egui::pos2(rect.right() - button_width, rect.top() + 1.0),
            egui::pos2(rect.right() - 2.0, rect.bottom() - 1.0),
        );
        let clicked = ui
            .put(button_rect, egui::Button::new(label).small())
            .clicked();
        row.button_clicked = clicked;
        row.clicked &= !clicked;
    }
    let tooltip = match old_path {
        Some(old_path) => format!("{old_path} → {path}"),
        None => path.to_string(),
    };
    response.on_hover_text(tooltip);
    row
}

/// The files a commit changed, `selected_path` highlighted; returns the clicked file.
pub fn committed_files<'a>(
    ui: &mut egui::Ui,
    files: &'a [CommittedFileChange],
    selected_path: Option<&str>,
) -> Option<&'a CommittedFileChange> {
    let mut clicked = None;
    egui::ScrollArea::vertical()
        .id_salt("committed_files")
        .auto_shrink([false, false])
        .show_rows(ui, ROW_HEIGHT, files.len(), |ui, rows| {
            for file in &files[rows] {
                let old_path = match &file.status {
                    FileStatus::Renamed { old_path } | FileStatus::Copied { old_path } => {
                        Some(old_path.as_str())
                    }
                    _ => None,
                };
                let row = file_row(
                    ui,
                    &file.path,
                    old_path,
                    committed_icon(&file.status),
                    selected_path == Some(file.path.as_str()),
                    None,
                );
                if row.clicked {
                    clicked = Some(file);
                }
            }
        });
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_the_folder_from_the_file_name() {
        assert_eq!(split_path("src/app/main.rs"), ("src/app", "main.rs"));
        assert_eq!(split_path("README.md"), ("", "README.md"));
    }

    #[test]
    fn untracked_files_show_as_new() {
        assert_eq!(
            working_tree_icon(FileStatusKind::Untracked),
            working_tree_icon(FileStatusKind::New)
        );
    }
}
