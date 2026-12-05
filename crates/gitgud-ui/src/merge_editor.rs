//! A conflicted file: pick each region's side or edit it, then save and mark it resolved.

use std::path::Path;

use egui::{RichText, TextEdit};
use gitgud_core::repos::Refresh;
use gitgud_git::Git;
use gitgud_git::conflict::{self, Choice, Conflict, Region};
use gitgud_git::operation::GitOperation;

use crate::app::ViewContext;
use crate::loader::Loader;
use crate::theme;
use crate::toasts::Toast;

/// Common text longer than this shows only its first and last lines.
const COMMON_LINES_SHOWN: usize = 3;

#[derive(Default)]
pub struct MergeEditor {
    file: Loader<ConflictedFile>,
    /// The loaded file with the user's resolutions, for `file`'s key.
    resolving: Option<Resolving>,
}

/// A conflicted file as read from the working tree.
#[derive(Clone)]
enum ConflictedFile {
    Text(Vec<Region>),
    /// A binary file is kept whole: its version in git's stage 2 (ours) and 3 (theirs), `None` when deleted.
    Binary {
        ours: Option<Vec<u8>>,
        theirs: Option<Vec<u8>>,
    },
}

struct Resolving {
    file: ConflictedFile,
    /// One per conflict, in order; `None` keeps its markers.
    resolutions: Vec<Option<String>>,
}

fn read_conflicted_file(git: &Git, path: &str) -> Result<ConflictedFile, String> {
    let bytes = std::fs::read(git.cwd().join(path)).map_err(|error| error.to_string())?;
    match String::from_utf8(bytes) {
        Ok(text) if !text.contains('\0') => {
            Ok(ConflictedFile::Text(conflict::parse_conflicts(&text)))
        }
        _ => {
            let stage = |number: u8| git.run_bytes(&["show", &format!(":{number}:{path}")]).ok();
            Ok(ConflictedFile::Binary {
                ours: stage(2),
                theirs: stage(3),
            })
        }
    }
}

/// `path` is relative to the worktree.
pub fn show(ui: &mut egui::Ui, state: &mut MergeEditor, view: &mut ViewContext, path: &str) {
    let repos = view.repos;
    let Some(repo) = repos.current() else {
        return;
    };
    let cwd = repo.cwd().to_path_buf();
    let key = format!("{}\0{path}", cwd.display());
    if !state.file.is_for(&key) {
        let git = repo.git();
        let file_path = path.to_string();
        state.resolving = None;
        state.file.load(ui.ctx(), key, move || {
            read_conflicted_file(&git, &file_path)
        });
    }

    if state.resolving.is_none() {
        match state.file.result() {
            None => {
                ui.spinner();
                return;
            }
            Some(Err(error)) => {
                ui.label(RichText::new(error).color(theme::palette(ui).danger));
                return;
            }
            Some(Ok(file)) => {
                let conflict_count = match file {
                    ConflictedFile::Text(regions) => conflict::conflict_count(regions),
                    ConflictedFile::Binary { .. } => 0,
                };
                state.resolving = Some(Resolving {
                    file: file.clone(),
                    resolutions: vec![None; conflict_count],
                });
            }
        }
    }
    let Some(resolving) = &mut state.resolving else {
        return;
    };

    let file_path = cwd.join(path);
    let operation = repo.data().operation_in_progress;
    let saved = match &resolving.file {
        ConflictedFile::Text(regions) => show_text(
            ui,
            view,
            path,
            &file_path,
            operation,
            regions,
            &mut resolving.resolutions,
        ),
        ConflictedFile::Binary { ours, theirs } => show_binary(
            ui,
            view,
            path,
            &file_path,
            ours.as_deref(),
            theirs.as_deref(),
        ),
    };
    if saved {
        // Read again next frame: the file no longer has the markers.
        *state = MergeEditor::default();
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

fn title(ui: &mut egui::Ui, path: &str, operation: Option<GitOperation>) {
    ui.label(
        RichText::new(format!("Resolve conflict: {}", file_name(path)))
            .strong()
            .color(theme::palette(ui).warning),
    )
    .on_hover_text(path);
    if let Some(operation) = operation {
        ui.weak(operation.label());
    }
}

/// What ours and theirs are, when the operation swaps the usual meaning.
fn sides_hint(operation: Option<GitOperation>) -> Option<&'static str> {
    match operation {
        Some(GitOperation::Rebase) => Some(
            "Ours is the upstream, with the commits already replayed; theirs is your commit being replayed.",
        ),
        Some(GitOperation::Revert) => Some("Theirs undoes the reverted commit."),
        _ => None,
    }
}

/// Writes `content` and marks the file resolved; returns whether it was written.
fn save(view: &mut ViewContext, path: &str, file_path: &Path, content: &[u8]) -> bool {
    match std::fs::write(file_path, content) {
        Ok(()) => {
            view.git(&["add", "--", path], Refresh::Status);
            true
        }
        Err(error) => {
            view.toasts
                .push(Toast::error(format!("Couldn't save {path}")).with_detail(error.to_string()));
            false
        }
    }
}

fn show_text(
    ui: &mut egui::Ui,
    view: &mut ViewContext,
    path: &str,
    file_path: &Path,
    operation: Option<GitOperation>,
    regions: &[Region],
    resolutions: &mut [Option<String>],
) -> bool {
    let conflicts: Vec<&Conflict> = regions
        .iter()
        .filter_map(|region| match region {
            Region::Conflict(conflict) => Some(conflict),
            Region::Common(_) => None,
        })
        .collect();
    let unresolved_count = resolutions
        .iter()
        .filter(|resolution| resolution.is_none())
        .count();

    let mut saved = false;
    ui.horizontal(|ui| {
        title(ui, path, operation);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let save_button = ui
                .add_enabled(
                    unresolved_count == 0,
                    egui::Button::new("Save and mark resolved"),
                )
                .on_disabled_hover_text(format!("{unresolved_count} conflicts left to resolve"));
            if save_button.clicked() {
                let content = conflict::resolved_text(regions, resolutions);
                saved = save(view, path, file_path, content.as_bytes());
            }
            if !conflicts.is_empty() {
                for (label, choice) in [("All theirs", Choice::Theirs), ("All ours", Choice::Ours)]
                {
                    if ui.button(label).clicked() {
                        for (resolution, conflict) in resolutions.iter_mut().zip(&conflicts) {
                            *resolution = Some(conflict.take(choice));
                        }
                    }
                }
                ui.weak(format!(
                    "{unresolved_count} of {} unresolved",
                    conflicts.len()
                ));
            }
        });
    });
    if let Some(hint) = sides_hint(operation) {
        ui.weak(hint);
    }
    ui.separator();
    if conflicts.is_empty() {
        ui.weak("No conflict markers left: save to mark the file resolved.");
        return saved;
    }

    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .show(ui, |ui| {
            let mut conflict_index = 0;
            for region in regions {
                match region {
                    Region::Common(text) => show_common(ui, text),
                    Region::Conflict(conflict) => {
                        show_conflict(
                            ui,
                            conflict_index,
                            conflicts.len(),
                            conflict,
                            &mut resolutions[conflict_index],
                        );
                        conflict_index += 1;
                    }
                }
            }
        });
    saved
}

fn show_common(ui: &mut egui::Ui, text: &str) {
    let lines: Vec<&str> = text.lines().collect();
    let muted = theme::palette(ui).text_muted;
    let code = |ui: &mut egui::Ui, lines: &[&str]| {
        ui.label(RichText::new(lines.join("\n")).monospace().color(muted));
    };
    if lines.len() <= 2 * COMMON_LINES_SHOWN + 1 {
        code(ui, &lines);
    } else {
        code(ui, &lines[..COMMON_LINES_SHOWN]);
        ui.weak(format!(
            "… {} unchanged lines",
            lines.len() - 2 * COMMON_LINES_SHOWN
        ));
        code(ui, &lines[lines.len() - COMMON_LINES_SHOWN..]);
    }
}

fn show_conflict(
    ui: &mut egui::Ui,
    index: usize,
    count: usize,
    conflict: &Conflict,
    resolution: &mut Option<String>,
) {
    let palette = theme::palette(ui);
    let stroke_color = if resolution.is_some() {
        palette.success
    } else {
        palette.warning
    };
    egui::Frame::group(ui.style())
        .stroke(egui::Stroke::new(1.0, stroke_color))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.strong(format!("Conflict {} of {count}", index + 1));
                let mut choices = vec![
                    (format!("Take ours ({})", conflict.ours_label), Choice::Ours),
                    (
                        format!("Take theirs ({})", conflict.theirs_label),
                        Choice::Theirs,
                    ),
                    ("Take both".to_string(), Choice::Both),
                ];
                if conflict.base.is_some() {
                    choices.push(("Take base".to_string(), Choice::Base));
                }
                for (label, choice) in choices {
                    if ui.small_button(label).clicked() {
                        *resolution = Some(conflict.take(choice));
                    }
                }
                if resolution.is_some() && ui.small_button("Reset").clicked() {
                    *resolution = None;
                }
            });

            let mut sides = vec![(
                format!("Ours: {}", conflict.ours_label),
                &conflict.ours,
                palette.diff_removed_line,
            )];
            if let Some((label, base)) = &conflict.base {
                sides.push((format!("Base: {label}"), base, palette.row_hover));
            }
            sides.push((
                format!("Theirs: {}", conflict.theirs_label),
                &conflict.theirs,
                palette.diff_added_line,
            ));
            ui.columns(sides.len(), |columns| {
                for (column, (label, text, fill)) in columns.iter_mut().zip(sides) {
                    column.weak(label);
                    egui::Frame::new()
                        .fill(fill)
                        .inner_margin(4.0)
                        .show(column, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new(text.trim_end_matches(['\n', '\r'])).monospace(),
                            );
                        });
                }
            });

            ui.weak("Result");
            match resolution {
                Some(text) => {
                    ui.add(
                        TextEdit::multiline(text)
                            .id_salt(("merge-result", index))
                            .code_editor()
                            .desired_rows(1)
                            .desired_width(f32::INFINITY),
                    );
                }
                None => {
                    ui.horizontal(|ui| {
                        ui.weak("Unresolved: take a side, or");
                        if ui.small_button("Edit").clicked() {
                            *resolution = Some(conflict.take(Choice::Both));
                        }
                    });
                }
            }
        });
    ui.add_space(4.0);
}

fn show_binary(
    ui: &mut egui::Ui,
    view: &mut ViewContext,
    path: &str,
    file_path: &Path,
    ours: Option<&[u8]>,
    theirs: Option<&[u8]>,
) -> bool {
    ui.horizontal(|ui| title(ui, path, None));
    ui.separator();
    ui.label("Binary file: it can't be merged line by line, keep one version whole.");

    let mut saved = false;
    ui.horizontal(|ui| {
        for (label, version) in [("Keep ours", ours), ("Keep theirs", theirs)] {
            let button = match version {
                Some(bytes) => egui::Button::new(format!("{label} ({} bytes)", bytes.len())),
                None => egui::Button::new(format!("{label} (deleted)")),
            };
            if ui.add(button).clicked() {
                saved = match version {
                    Some(bytes) => save(view, path, file_path, bytes),
                    None => {
                        view.git(&["rm", "--", path], Refresh::Status);
                        true
                    }
                };
            }
        }
    });
    saved
}
