//! Context menu rows as 2.x's: an icon column, padded labels, uppercase group headers.

use std::sync::{Arc, Mutex};

use egui::containers::menu::SubMenu;
use egui::{Id, KeyboardShortcut, Response, Ui};
use gitgud_core::conflict_prediction::{ConflictPredictions, ConflictWarning, conflict_warning};
use gitgud_core::repos::Repo;

use crate::{fonts, theme};

mod keys;
mod row;

pub use keys::{COPY, COPY_FULL_PATH, RENAME, is_shortcut_pass, letter, run_shortcuts};
use row::{PADDING_X, RowLook, row};

/// An item's text color, as 2.x's menu item classes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Normal,
    /// Predicted to conflict.
    Warning,
    /// Destroys work.
    Danger,
}

/// A clickable row: `icon`, a Font Awesome glyph or "", then `label`. Fills the menu's width.
pub fn item(ui: &mut Ui, icon: &str, label: &str, enabled: bool, tone: Tone) -> Response {
    let look = RowLook {
        icon,
        enabled,
        tone,
        shortcut: None,
        opens_submenu: false,
    };
    row(ui, label, look)
}

/// A row opening a submenu of `content` on hover, with the label's icon and an arrow.
pub fn submenu<R>(ui: &mut Ui, label: impl AsRef<str>, content: impl FnOnce(&mut Ui) -> R) {
    let label = label.as_ref();
    if is_shortcut_pass(ui) {
        content(ui);
        return;
    }
    let look = RowLook {
        icon: icon_for(label),
        enabled: true,
        tone: tone_for(label),
        shortcut: None,
        opens_submenu: true,
    };
    let response = row(ui, label, look);
    SubMenu::new().show(ui, &response, content);
}

/// A group's title: small, uppercase, muted, with an optional icon.
pub fn header(ui: &mut Ui, icon: &str, title: &str) {
    let palette = theme::palette(ui);
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.add_space(PADDING_X);
        if !icon.is_empty() {
            ui.label(
                egui::RichText::new(icon)
                    .size(11.0)
                    .color(palette.text_muted),
            );
        }
        let text = egui::RichText::new(title.to_uppercase())
            .size(11.0)
            .extra_letter_spacing(0.6)
            .color(palette.text_muted);
        ui.label(text);
    });
    ui.add_space(2.0);
}

/// A separator line with room above and below.
pub fn separator(ui: &mut Ui) {
    ui.add(egui::Separator::default().spacing(12.0));
}

/// An item whose icon and color follow from its label, as 2.x's menus.
pub fn button(ui: &mut Ui, label: impl AsRef<str>) -> Response {
    shortcut_button(ui, true, label, None)
}

pub fn button_enabled(ui: &mut Ui, enabled: bool, label: impl AsRef<str>) -> Response {
    shortcut_button(ui, enabled, label, None)
}

/// An item also run by `shortcut`, which it shows; see [`run_shortcuts`].
pub fn shortcut_button(
    ui: &mut Ui,
    enabled: bool,
    label: impl AsRef<str>,
    shortcut: Option<KeyboardShortcut>,
) -> Response {
    let label = label.as_ref();
    let look = RowLook {
        icon: icon_for(label),
        enabled,
        tone: tone_for(label),
        shortcut,
        opens_submenu: false,
    };
    row(ui, label, look)
}

/// 2.x's icon for an item, from the verb its label starts with.
pub fn icon_for(label: &str) -> &'static str {
    let label = label.to_lowercase();
    let starts = |prefixes: &[&str]| prefixes.iter().any(|prefix| label.starts_with(prefix));
    if starts(&["interactive"]) {
        fonts::LIST_OL
    } else if starts(&["fast-forward", "fast forward"]) {
        fonts::FORWARD
    } else if starts(&["cherry"]) {
        fonts::HAND_GRAB
    } else if starts(&["switch to worktree", "create worktree"]) {
        fonts::TREE
    } else if starts(&["checkout", "switch"]) {
        fonts::SIGN_IN
    } else if starts(&["copy"]) {
        fonts::COPY
    } else if starts(&["create tag"]) {
        fonts::TAG
    } else if starts(&["create", "new", "stage", "add"]) {
        fonts::PLUS
    } else if starts(&["unstage"]) {
        fonts::MINUS
    } else if starts(&["delete", "remove", "drop", "discard", "prune"]) {
        fonts::TRASH
    } else if starts(&["edit", "rename", "annotate", "reword", "amend"]) {
        fonts::PENCIL
    } else if starts(&["fetch", "pull"]) {
        fonts::CLOUD_DOWNLOAD
    } else if starts(&["push"]) {
        fonts::CLOUD_UPLOAD
    } else if starts(&["merge"]) {
        fonts::COMPRESS
    } else if starts(&["rebase"]) {
        fonts::CODE_FORK
    } else if starts(&["squash"]) {
        fonts::CUT
    } else if starts(&["set upstream", "unset upstream"]) {
        fonts::LINK
    } else if starts(&["apply"]) {
        fonts::DOWNLOAD
    } else if starts(&["pop"]) {
        fonts::LEVEL_DOWN
    } else if starts(&["move"]) && label.contains("up") {
        fonts::ARROW_UP
    } else if starts(&["move"]) {
        fonts::ARROW_DOWN
    } else if starts(&["revert", "restore", "reset", "undo"]) {
        fonts::UNDO
    } else if starts(&["blame"]) {
        fonts::USER
    } else if starts(&["file history", "history"]) {
        fonts::HISTORY
    } else if starts(&["show in folder", "reveal"]) {
        fonts::FOLDER_OPEN
    } else if starts(&["open"]) {
        fonts::EXTERNAL_LINK
    } else if starts(&["ignore"]) {
        fonts::EYE_SLASH
    } else if starts(&["paste"]) {
        fonts::PASTE
    } else if starts(&["clear"]) {
        fonts::ERASER
    } else if starts(&["kill"]) {
        fonts::CLOSE
    } else {
        ""
    }
}

/// `label` and its tooltip when merging `theirs` into HEAD would conflict, predicted once per pair for the session.
/// Predicting runs git: not on a shortcut pass, which never shows the label.
pub fn predicted_conflict_warning(
    ui: &Ui,
    repo: &Repo,
    label: &str,
    theirs: &str,
) -> Option<ConflictWarning> {
    if is_shortcut_pass(ui) {
        return None;
    }
    let head_sha = repo.head_sha()?;
    let predictions = ui.data_mut(|data| {
        data.get_temp_mut_or_default::<Arc<Mutex<ConflictPredictions>>>(Id::unique(
            "menu-conflict-predictions",
        ))
        .clone()
    });
    let mut predictions = predictions.lock().ok()?;
    conflict_warning(label, predictions.predict(&repo.git(), head_sha, theirs))
}

/// Red for an item destroying work, the warning color for one predicted to conflict.
pub fn tone_for(label: &str) -> Tone {
    let label = label.to_lowercase();
    let destroys = ["delete", "remove", "drop", "discard", "kill", "hard:"];
    if destroys.iter().any(|prefix| label.starts_with(prefix)) {
        Tone::Danger
    } else if label.contains("conflicting file") {
        Tone::Warning
    } else {
        Tone::Normal
    }
}

#[cfg(test)]
mod tests;
