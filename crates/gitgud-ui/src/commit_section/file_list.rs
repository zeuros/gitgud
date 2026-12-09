//! File rows, as a list or a tree: a status icon, the folder muted then the file name, and a button shown on hover.

use std::collections::HashSet;

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align2, Color32, FontId, Key, Modifiers, Rect, RichText, Sense, Stroke, StrokeKind, vec2,
};
use gitgud_git::commit::{CommittedFileChange, FileStatus};
use gitgud_git::status::FileStatusKind;

use super::file_tree::{self, TreeRow};
use crate::theme;

pub const ROW_HEIGHT: f32 = 24.0;
const ICON_WIDTH: f32 = 22.0;
const BUTTON_WIDTH: f32 = 76.0;
const INDENT_WIDTH: f32 = 14.0;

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
pub struct RowResponse {
    pub clicked: bool,
    pub button_clicked: bool,
    /// The row's own response, for its context menu.
    pub response: egui::Response,
}

/// One file row filling the width; `button` (label, tooltip) is shown while the row is hovered.
/// With a `tree_depth` the row is indented and shows the file name alone.
pub fn file_row(
    ui: &mut egui::Ui,
    path: &str,
    old_path: Option<&str>,
    icon: StatusIcon,
    is_selected: bool,
    button: Option<(&str, &str)>,
    tree_depth: Option<usize>,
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
    let indent = tree_depth.map_or(0.0, |depth| depth as f32 * INDENT_WIDTH);
    painter.text(
        rect.left_center() + vec2(indent + ICON_WIDTH / 2.0, 0.0),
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
    let text_left = rect.left() + indent + ICON_WIDTH + 2.0;
    let text_width = (rect.right() - text_left - button_width - 4.0).max(0.0);
    let (folder, file_name) = if tree_depth.is_some() {
        ("", split_path(path).1)
    } else {
        split_path(path)
    };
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
        response: response.clone(),
    };
    if let Some((label, button_tooltip)) = button.filter(|_| is_hovered) {
        let button_rect = Rect::from_min_max(
            egui::pos2(rect.right() - button_width, rect.top() + 1.0),
            egui::pos2(rect.right() - 2.0, rect.bottom() - 1.0),
        );
        let clicked = ui
            .put(button_rect, egui::Button::new(label).small())
            .on_hover_text(button_tooltip)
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

/// The list/tree toggle and the folders collapsed in the tree, kept between frames.
#[derive(Default)]
pub struct FileListView {
    pub is_tree: bool,
    /// Keyed by the list's `id_salt` and the folder's path.
    collapsed_folder_keys: HashSet<(String, String)>,
}

/// A file to draw.
pub struct FileEntry<'a> {
    pub path: &'a str,
    pub old_path: Option<&'a str>,
    pub icon: StatusIcon,
}

/// What the user did in a file list; indexes are into the entries.
#[derive(Default)]
pub struct FilesResponse {
    pub clicked: Option<usize>,
    pub button_clicked: Option<usize>,
    /// The drawn file rows' responses, for their context menus.
    pub rows: Vec<(usize, egui::Response)>,
    /// The drawn folder rows' responses, with the files under each, for their context menus.
    pub folder_rows: Vec<(Vec<usize>, egui::Response)>,
    /// The files in display order, whatever the list or tree order of the entries.
    pub visible_files: Vec<usize>,
    /// The modifier keys held when a row was clicked.
    pub modifiers: Modifiers,
    /// The list takes the keys: the pointer is over it and no widget has the focus.
    pub has_keyboard: bool,
}

/// Where a file menu's items run from: a row's context menu, or the keys pressed over the list.
pub enum FileMenu<'a> {
    Context(&'a egui::Response),
    Shortcuts(&'a mut egui::Ui),
}

/// A small button switching between the list and the tree.
pub fn view_toggle(ui: &mut egui::Ui, view: &mut FileListView) {
    let (glyph, tooltip) = if view.is_tree {
        ("\u{f0ca}", "Show files as a list")
    } else {
        ("\u{f0e8}", "Show files as a tree")
    };
    let toggle = ui
        .add(egui::Button::new(RichText::new(glyph).small()).frame(false))
        .on_hover_text(tooltip);
    if toggle.clicked() {
        view.is_tree = !view.is_tree;
    }
}

fn folder_row(ui: &mut egui::Ui, label: &str, depth: usize, is_collapsed: bool) -> egui::Response {
    let palette = theme::palette(ui);
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), Sense::click());
    let painter = ui.painter_at(rect);
    if ui.rect_contains_pointer(rect) {
        painter.rect(
            rect,
            4.0,
            palette.row_hover,
            Stroke::NONE,
            StrokeKind::Inside,
        );
    }
    let left = rect.left() + depth as f32 * INDENT_WIDTH;
    let (caret, folder) = if is_collapsed {
        ("\u{f054}", "\u{f07b}")
    } else {
        ("\u{f078}", "\u{f07c}")
    };
    painter.text(
        egui::pos2(left + 8.0, rect.center().y),
        Align2::CENTER_CENTER,
        caret,
        FontId::proportional(9.0),
        palette.text_muted,
    );
    painter.text(
        egui::pos2(left + ICON_WIDTH, rect.center().y),
        Align2::CENTER_CENTER,
        folder,
        FontId::proportional(12.0),
        palette.text_muted,
    );
    let font = egui::TextStyle::Body.resolve(ui.style());
    painter.text(
        egui::pos2(left + ICON_WIDTH + 12.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        font,
        palette.text_muted,
    );
    response.on_hover_text(label)
}

enum Visible {
    Folder {
        label: String,
        folder_key: (String, String),
        depth: usize,
        is_collapsed: bool,
    },
    File {
        index: usize,
        tree_depth: Option<usize>,
    },
}

/// The entries as a list, or as a tree with collapsible folders; the arrow keys, while the pointer is over the
/// list, select the previous or next file.
pub fn show_files(
    ui: &mut egui::Ui,
    id_salt: &str,
    entries: &[FileEntry],
    view: &mut FileListView,
    selected_paths: &[&str],
    button: Option<(&str, &str)>,
) -> FilesResponse {
    let visible: Vec<Visible> = if view.is_tree {
        let paths: Vec<&str> = entries.iter().map(|entry| entry.path).collect();
        let collapsed: HashSet<String> = view
            .collapsed_folder_keys
            .iter()
            .filter(|(salt, _)| salt == id_salt)
            .map(|(_, folder_path)| folder_path.clone())
            .collect();
        file_tree::rows(&paths, &collapsed)
            .into_iter()
            .map(|row| match row {
                TreeRow::Folder {
                    label,
                    folder_path,
                    depth,
                    is_collapsed,
                } => Visible::Folder {
                    label,
                    folder_key: (id_salt.to_string(), folder_path),
                    depth,
                    is_collapsed,
                },
                TreeRow::File {
                    file_index, depth, ..
                } => Visible::File {
                    index: file_index,
                    tree_depth: Some(depth),
                },
            })
            .collect()
    } else {
        (0..entries.len())
            .map(|index| Visible::File {
                index,
                tree_depth: None,
            })
            .collect()
    };

    let mut response = FilesResponse::default();
    let area = crate::scrollbars::show_rows(
        ui,
        egui::ScrollArea::vertical()
            .id_salt(id_salt)
            .auto_shrink([false, false]),
        ROW_HEIGHT,
        visible.len(),
        |ui, rows| {
            for row in &visible[rows] {
                match row {
                    Visible::Folder {
                        label,
                        folder_key,
                        depth,
                        is_collapsed,
                    } => {
                        let folder_response = folder_row(ui, label, *depth, *is_collapsed);
                        if folder_response.clicked()
                            && !view.collapsed_folder_keys.remove(folder_key)
                        {
                            view.collapsed_folder_keys.insert(folder_key.clone());
                        }
                        let prefix = format!("{}/", folder_key.1);
                        let files_under = (0..entries.len())
                            .filter(|index| entries[*index].path.starts_with(&prefix))
                            .collect();
                        response.folder_rows.push((files_under, folder_response));
                    }
                    Visible::File { index, tree_depth } => {
                        let entry = &entries[*index];
                        let row = file_row(
                            ui,
                            entry.path,
                            entry.old_path,
                            entry.icon,
                            selected_paths.contains(&entry.path),
                            button,
                            *tree_depth,
                        );
                        if row.button_clicked {
                            response.button_clicked = Some(*index);
                        }
                        if row.clicked {
                            response.clicked = Some(*index);
                            response.modifiers = ui.input(|input| input.modifiers);
                        }
                        response.rows.push((*index, row.response));
                    }
                }
            }
        },
    );

    response.visible_files = visible
        .iter()
        .filter_map(|row| match row {
            Visible::File { index, .. } => Some(*index),
            Visible::Folder { .. } => None,
        })
        .collect();
    response.has_keyboard =
        ui.rect_contains_pointer(area.inner_rect) && ui.memory(|memory| memory.focused().is_none());
    if response.clicked.is_none() && response.has_keyboard {
        let files = &response.visible_files;
        let current = files
            .iter()
            .position(|index| selected_paths.last() == Some(&entries[*index].path));
        let step = ui.input_mut(|input| {
            if input.consume_key(Modifiers::NONE, Key::ArrowDown) {
                Some(1)
            } else if input.consume_key(Modifiers::NONE, Key::ArrowUp) {
                Some(-1)
            } else {
                None
            }
        });
        if let Some(step) = step {
            response.clicked =
                next_file_position(current, step, files.len()).map(|position| files[position]);
            response.modifiers = Modifiers::NONE;
        }
    }
    response
}

/// Where an arrow key goes from `current` among `count` files: the first or last when nothing is selected.
fn next_file_position(current: Option<usize>, step: isize, count: usize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    Some(match current {
        None if step > 0 => 0,
        None => count - 1,
        Some(position) => position.saturating_add_signed(step).min(count - 1),
    })
}

/// The files a commit changed, `selected_path` highlighted; returns the clicked file.
/// `row_menu` gets each drawn row's response, and the keys for the selected file.
pub fn committed_files<'a>(
    ui: &mut egui::Ui,
    files: &'a [CommittedFileChange],
    view: &mut FileListView,
    selected_path: Option<&str>,
    mut row_menu: impl FnMut(FileMenu, &CommittedFileChange),
) -> Option<&'a CommittedFileChange> {
    let entries: Vec<FileEntry> = files
        .iter()
        .map(|file| FileEntry {
            path: &file.path,
            old_path: match &file.status {
                FileStatus::Renamed { old_path } | FileStatus::Copied { old_path } => {
                    Some(old_path.as_str())
                }
                _ => None,
            },
            icon: committed_icon(&file.status),
        })
        .collect();
    let response = show_files(
        ui,
        "committed_files",
        &entries,
        view,
        selected_path.as_slice(),
        None,
    );
    for (index, row_response) in &response.rows {
        row_menu(FileMenu::Context(row_response), &files[*index]);
    }
    if response.has_keyboard
        && response.clicked.is_none()
        && let Some(file) = files
            .iter()
            .find(|file| Some(file.path.as_str()) == selected_path)
    {
        row_menu(FileMenu::Shortcuts(ui), file);
    }
    response.clicked.map(|index| &files[index])
}

#[cfg(test)]
mod tests;
