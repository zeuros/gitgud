//! A conflicted file: pick each region's side or edit it, then save and mark it resolved.

use std::path::Path;

use egui::RichText;
use gitgud_core::repos::Refresh;
use gitgud_git::Git;
use gitgud_git::operation::GitOperation;
use rustext_diff::{DEFAULT_CONFLICT_MARKER_SIZE, MarkedMerge, parse_conflict_markers};
use rustext_egui::{MergeDocument, MergeEditor};
use rustext_syntax::SyntaxHighlighter;
use rustext_workspace::EditorconfigSettings;

use crate::app::ViewContext;
use crate::editor::{self, EditorStyle};
use crate::loader::Loader;
use crate::theme;
use crate::toasts::Toast;

#[derive(Default)]
pub struct MergeEditorState {
    file: Loader<ConflictedFile>,
    /// The loaded file with the user's resolutions, for `file`'s key.
    resolving: Option<Resolving>,
    style: EditorStyle,
}

/// A conflicted file as read from the working tree.
#[derive(Clone)]
enum ConflictedFile {
    Text(MarkedMerge),
    /// A binary file is kept whole: its version in git's stage 2 (ours) and 3 (theirs), `None` when deleted.
    Binary {
        ours: Option<Vec<u8>>,
        theirs: Option<Vec<u8>>,
    },
}

enum Resolving {
    Text(Box<TextResolving>),
    Binary {
        ours: Option<Vec<u8>>,
        theirs: Option<Vec<u8>>,
    },
}

/// A text file's merge: ours, theirs and the result, with their syntax colors.
struct TextResolving {
    document: MergeDocument,
    /// Highlighters of ours, theirs and the result.
    stylers: [SyntaxHighlighter; 3],
    ours_label: String,
    theirs_label: String,
}

impl TextResolving {
    fn new(
        path: &str,
        merge: MarkedMerge,
        style: &EditorStyle,
        settings: &EditorconfigSettings,
    ) -> Self {
        let labels = merge.labels.first().cloned().unwrap_or_default();
        let stylers = [
            style.highlighter(path, &merge.input.ours),
            style.highlighter(path, &merge.input.theirs),
            style.highlighter(path, &merge.input.ours),
        ];
        let mut document = MergeDocument::with_regions(merge.input, merge.regions);
        for state in [
            &mut document.ours,
            &mut document.theirs,
            &mut document.result,
        ] {
            settings.apply(&mut state.config);
        }
        Self {
            document,
            stylers,
            ours_label: label_or(labels.ours, "Ours"),
            theirs_label: label_or(labels.theirs, "Theirs"),
        }
    }
}

fn label_or(label: String, fallback: &str) -> String {
    if label.is_empty() {
        fallback.to_string()
    } else {
        label
    }
}

fn read_conflicted_file(git: &Git, path: &str) -> Result<ConflictedFile, String> {
    let bytes = std::fs::read(git.cwd().join(path)).map_err(|error| error.to_string())?;
    match String::from_utf8(bytes) {
        Ok(text) if !text.contains('\0') => {
            parse_conflict_markers(&text, DEFAULT_CONFLICT_MARKER_SIZE)
                .map(ConflictedFile::Text)
                .map_err(|error| error.to_string())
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

impl MergeEditorState {
    /// Forgets the file: reopened, it's read again, as the next conflict on it may differ.
    pub fn close(&mut self) {
        self.file = Loader::default();
        self.resolving = None;
    }
}

/// `path` is relative to the worktree.
pub fn show(ui: &mut egui::Ui, state: &mut MergeEditorState, view: &mut ViewContext, path: &str) {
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
    if state.style.update(ui)
        && let Some(Resolving::Text(resolving)) = &mut state.resolving
    {
        for styler in &mut resolving.stylers {
            styler.set_theme(state.style.syntax_theme());
        }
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
            Some(Ok(ConflictedFile::Text(merge))) => {
                let settings = editor::editorconfig_settings(editor::working_tree_path(view), path);
                state.style.follow_editorconfig(&settings);
                let resolving = TextResolving::new(path, merge.clone(), &state.style, &settings);
                state.resolving = Some(Resolving::Text(Box::new(resolving)));
            }
            Some(Ok(ConflictedFile::Binary { ours, theirs })) => {
                state.resolving = Some(Resolving::Binary {
                    ours: ours.clone(),
                    theirs: theirs.clone(),
                });
            }
        }
    }
    let Some(resolving) = &mut state.resolving else {
        return;
    };

    let file_path = cwd.join(path);
    let operation = repo.data().operation_in_progress;
    let saved = match resolving {
        Resolving::Text(resolving) => show_text(
            ui,
            view,
            path,
            &file_path,
            operation,
            &state.style,
            resolving,
        ),
        Resolving::Binary { ours, theirs } => show_binary(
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
        state.file = Loader::default();
        state.resolving = None;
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
    style: &EditorStyle,
    resolving: &mut TextResolving,
) -> bool {
    let unresolved_count = resolving.document.unresolved_conflict_count();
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
                let content = resolving.document.result_text();
                saved = save(view, path, file_path, content.as_bytes());
            }
        });
    });
    if let Some(hint) = sides_hint(operation) {
        ui.weak(hint);
    }
    ui.separator();

    let [ours_styler, theirs_styler, result_styler] = &mut resolving.stylers;
    MergeEditor::new(
        &mut resolving.document,
        &style.view_config,
        &style.theme,
        &style.keymap,
    )
    .stylers([ours_styler, theirs_styler, result_styler])
    .labels(&resolving.ours_label, &resolving.theirs_label)
    .show(ui);
    saved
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
