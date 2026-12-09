//! The file rows' context menus, and the confirmation they and the log's menu ask before a destructive command.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use egui::{Button, Id, Key, RichText};
use gitgud_core::repos::{Refresh, Repo};
use gitgud_git::commit::{CommittedFileChange, FileStatus};
use gitgud_git::permalink::{permalink, remote_web_url};
use gitgud_git::status::{FileStatusKind, WorkingDirectoryFileChange};

use super::working_tree::FileList;
use crate::app::{UiAction, ViewContext};
use crate::menu;
use crate::theme;
use crate::toasts::Toast;

const PENDING_CONFIRMATION_ID: &str = "menus-pending-confirmation";

/// A git command run once the user confirms it.
#[derive(Clone, Debug, PartialEq)]
pub struct Confirmation {
    pub title: String,
    pub message: String,
    pub button_label: String,
    /// The git commands, run one after the other.
    pub steps: Vec<Vec<String>>,
    pub refresh: Refresh,
    /// Saved in the settings when "Don't show again" is ticked; `None` hides the tick.
    pub dont_ask_again_key: Option<&'static str>,
}

/// The key the discard changes confirmation is skipped under.
const DISCARD_CHANGES_KEY: &str = "discard-changes";

pub fn ask_confirmation(ctx: &egui::Context, confirmation: Confirmation) {
    ctx.data_mut(|data| data.insert_temp(Id::unique(PENDING_CONFIRMATION_ID), confirmation));
}

/// The modal of a pending confirmation; the commit section draws it once a pass.
pub fn show_confirmation(ui: &egui::Ui, view: &mut ViewContext) {
    let pending_id = Id::unique(PENDING_CONFIRMATION_ID);
    let Some(pending) = ui.data(|data| data.get_temp::<Confirmation>(pending_id)) else {
        return;
    };
    let is_skipped = pending
        .dont_ask_again_key
        .is_some_and(|key| view.settings.skipped_confirmations.contains(key));
    if is_skipped {
        ui.data_mut(|data| data.remove::<Confirmation>(pending_id));
        view.actions.push(UiAction::GitSteps {
            steps: pending.steps,
            refresh: pending.refresh,
        });
        return;
    }
    let palette = theme::palette(ui);
    let ticked_id = Id::unique("menus-confirmation-dont-ask-again");
    let mut is_dont_ask_again_ticked = ui.data(|data| data.get_temp(ticked_id).unwrap_or(false));
    let mut is_confirmed = false;
    let mut is_cancelled = false;
    let modal =
        theme::modal(ui.ctx(), Id::unique("menus-confirmation-modal")).show(ui.ctx(), |ui| {
            ui.set_max_width(400.0);
            ui.heading(&pending.title);
            ui.label(&pending.message);
            if pending.dont_ask_again_key.is_some() {
                ui.checkbox(&mut is_dont_ask_again_ticked, "Don't show again");
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let confirm =
                    Button::new(RichText::new(&pending.button_label).color(palette.danger));
                is_confirmed = ui.add(confirm).clicked();
                is_cancelled = ui.button("Cancel").clicked();
            });
        });
    if !is_confirmed && !is_cancelled && !modal.should_close() {
        ui.data_mut(|data| data.insert_temp(ticked_id, is_dont_ask_again_ticked));
        return;
    }

    ui.data_mut(|data| {
        data.remove::<Confirmation>(pending_id);
        data.remove::<bool>(ticked_id);
    });
    if is_confirmed {
        if let Some(key) = pending.dont_ask_again_key
            && is_dont_ask_again_ticked
        {
            let mut settings = view.settings.clone();
            settings.skipped_confirmations.insert(key.to_string());
            view.actions
                .push(UiAction::SaveSettings(Box::new(settings)));
        }
        view.actions.push(UiAction::GitSteps {
            steps: pending.steps,
            refresh: pending.refresh,
        });
    }
}

/// The web page of the repository's `origin`, else of its first remote.
pub fn repo_web_url(repo: &Repo) -> Option<String> {
    let remotes = &repo.data().remotes;
    let remote = remotes
        .iter()
        .find(|remote| remote.name == "origin")
        .or(remotes.first())?;
    remote_web_url(&remote.url)
}

/// Copies `text` and says so.
pub fn copy(ui: &egui::Ui, view: &mut ViewContext, text: String, what: &str) {
    ui.ctx().copy_text(text);
    view.toasts.push(Toast::success(format!("{what} copied")));
}

/// The working tree files' menu: stage or unstage, discard, ignore, open and copy the path; it acts on all `files`.
pub fn working_tree_file_menu(
    response: &egui::Response,
    repo: &Repo,
    files: &[&WorkingDirectoryFileChange],
    list: FileList,
    view: &mut ViewContext,
) {
    response.context_menu(|ui| working_tree_file_items(ui, repo, files, list, view));
}

/// Runs the item of the working tree files' menu whose shortcut was pressed.
pub fn working_tree_file_shortcuts(
    ui: &mut egui::Ui,
    repo: &Repo,
    files: &[&WorkingDirectoryFileChange],
    list: FileList,
    view: &mut ViewContext,
) {
    menu::run_shortcuts(ui, |ui| {
        working_tree_file_items(ui, repo, files, list, view);
    });
}

fn working_tree_file_items(
    ui: &mut egui::Ui,
    repo: &Repo,
    files: &[&WorkingDirectoryFileChange],
    list: FileList,
    view: &mut ViewContext,
) {
    let Some(&file) = files.first() else {
        return;
    };
    let is_single = files.len() == 1;
    let file_name = file_name(&file.path);
    let (verb, args, shortcut) = match list {
        FileList::Conflicted => ("Mark resolved", "add", None),
        FileList::Unstaged => ("Stage", "add", Some(menu::letter(Key::S))),
        FileList::Staged => ("Unstage", "reset", Some(menu::letter(Key::U))),
    };
    let label = if is_single {
        verb.to_string()
    } else {
        format!("{verb} {} files", files.len())
    };
    if menu::shortcut_button(ui, true, &label, shortcut).clicked() {
        let mut git_args = if args == "add" {
            vec!["add", "--"]
        } else {
            vec!["reset", "-q", "--"]
        };
        for file in files {
            git_args.push(file.path.as_str());
            if list == FileList::Staged {
                git_args.extend(file.old_path.as_deref());
            }
        }
        view.git(&git_args, Refresh::Status);
    }
    if list == FileList::Unstaged && menu::button(ui, "Discard changes…").clicked() {
        let what = if is_single {
            file_name.to_string()
        } else {
            format!("{} files", files.len())
        };
        ask_confirmation(
            ui.ctx(),
            Confirmation {
                title: format!("Discard changes to {what}?"),
                message: "The changes not staged are lost: this can't be undone.".into(),
                button_label: "Discard".into(),
                steps: discard_steps(files),
                refresh: Refresh::Status,
                dont_ask_again_key: Some(DISCARD_CHANGES_KEY),
            },
        );
    }
    if is_single && file.kind == FileStatusKind::Untracked {
        menu::submenu(ui, "Ignore", |ui| {
            for (label, pattern) in ignore_patterns(&file.path) {
                if menu::button(ui, label).clicked() {
                    add_to_gitignore(repo.cwd(), &pattern, view);
                }
            }
        });
    }
    if !is_single {
        return;
    }
    ui.separator();

    let full_path = repo.cwd().join(&file.path);
    if file.kind != FileStatusKind::Deleted && menu::button(ui, "Open file").clicked() {
        report(view, "Couldn't open the file", open_with_system(&full_path));
    }
    if menu::button(ui, "Show in folder").clicked() {
        report(view, "Couldn't show the folder", show_in_folder(&full_path));
    }
    copy_path_items(ui, view, &full_path, &file.path);
}

/// Copying the file's full path, Ctrl+Shift+C, or its path in the repository, Ctrl+C.
fn copy_path_items(ui: &mut egui::Ui, view: &mut ViewContext, full_path: &Path, path: &str) {
    if menu::shortcut_button(ui, true, "Copy file path", Some(menu::COPY_FULL_PATH)).clicked() {
        copy(ui, view, full_path.display().to_string(), "Path");
    }
    if menu::shortcut_button(ui, true, "Copy relative path", Some(menu::COPY)).clicked() {
        copy(ui, view, path.to_string(), "Path");
    }
}

/// A committed file's menu: open or restore it as it is in the commit, copy its path or link, show it.
pub fn committed_file_menu(
    response: &egui::Response,
    repo: &Repo,
    file: &CommittedFileChange,
    view: &mut ViewContext,
) {
    response.context_menu(|ui| committed_file_items(ui, repo, file, view));
}

/// Runs the item of a committed file's menu whose shortcut was pressed.
pub fn committed_file_shortcuts(
    ui: &mut egui::Ui,
    repo: &Repo,
    file: &CommittedFileChange,
    view: &mut ViewContext,
) {
    menu::run_shortcuts(ui, |ui| committed_file_items(ui, repo, file, view));
}

fn committed_file_items(
    ui: &mut egui::Ui,
    repo: &Repo,
    file: &CommittedFileChange,
    view: &mut ViewContext,
) {
    let file_name = file_name(&file.path);
    let short_sha: String = file.commitish.chars().take(7).collect();
    if file.status != FileStatus::Deleted {
        if menu::button(ui, "Open file at this commit").clicked() {
            report(
                view,
                "Couldn't open the file",
                extract_at_commit(repo, file).and_then(|path| open_with_system(&path)),
            );
        }
        if menu::button(ui, "Restore file from this commit…").clicked() {
            ask_confirmation(
                ui.ctx(),
                Confirmation {
                    title: format!("Restore {file_name}?"),
                    message: format!(
                        "The file is overwritten with its content at {short_sha} and staged. \
                             Uncommitted changes to it are lost."
                    ),
                    button_label: "Restore".into(),
                    steps: vec![
                        ["checkout", &file.commitish, "--", &file.path]
                            .map(String::from)
                            .to_vec(),
                    ],
                    refresh: Refresh::Status,
                    dont_ask_again_key: None,
                },
            );
        }
        ui.separator();
    }

    let full_path = repo.cwd().join(&file.path);
    copy_path_items(ui, view, &full_path, &file.path);
    if let Some(web_url) = repo_web_url(repo)
        && menu::button(ui, "Copy link to file").clicked()
    {
        let link = permalink(&web_url, &file.commitish, &file.path, 1, 1);
        let without_line = link.split('#').next().unwrap_or_default().to_string();
        copy(ui, view, without_line, "Link");
    }
    if menu::button(ui, "Show in folder").clicked() {
        if full_path.exists() {
            report(view, "Couldn't show the folder", show_in_folder(&full_path));
        } else {
            view.toasts.push(Toast::warning(format!(
                "{file_name} no longer exists in the working tree"
            )));
        }
    }
}

fn report(view: &mut ViewContext, summary: &str, result: io::Result<()>) {
    if let Err(error) = result {
        view.toasts
            .push(Toast::error(summary).with_detail(error.to_string()));
    }
}

fn file_name(path: &str) -> &str {
    path.rsplit_once('/').map_or(path, |(_, name)| name)
}

/// Restores unstaged files from the index and deletes the untracked ones.
fn discard_steps(files: &[&WorkingDirectoryFileChange]) -> Vec<Vec<String>> {
    let (untracked, tracked): (Vec<_>, Vec<_>) = files
        .iter()
        .partition(|file| file.kind == FileStatusKind::Untracked);
    let step = |command: &[&str], files: &[&&WorkingDirectoryFileChange]| {
        let paths = files.iter().map(|file| file.path.clone());
        command
            .iter()
            .map(|word| word.to_string())
            .chain(paths)
            .collect::<Vec<_>>()
    };
    let mut steps = Vec::new();
    if !tracked.is_empty() {
        steps.push(step(
            &["checkout", "--"],
            &tracked.iter().collect::<Vec<_>>(),
        ));
    }
    if !untracked.is_empty() {
        steps.push(step(
            &["clean", "-f", "--"],
            &untracked.iter().collect::<Vec<_>>(),
        ));
    }
    steps
}

/// The `.gitignore` patterns offered for an untracked file: itself, its extension, its folder.
fn ignore_patterns(path: &str) -> Vec<(String, String)> {
    let mut patterns = vec![(
        "Ignore this file".to_string(),
        format!("/{}", escape_ignore_pattern(path)),
    )];
    let name = file_name(path);
    if let Some((stem, extension)) = name.rsplit_once('.')
        && !stem.is_empty()
    {
        patterns.push((
            format!("Ignore all .{extension} files"),
            format!("*.{}", escape_ignore_pattern(extension)),
        ));
    }
    if let Some((folder, _)) = path.rsplit_once('/') {
        patterns.push((
            format!("Ignore {folder}/"),
            format!("/{}/", escape_ignore_pattern(folder)),
        ));
    }
    patterns
}

/// Escapes the wildcards and a leading `!` or `#`, which `.gitignore` reads as syntax.
fn escape_ignore_pattern(path: &str) -> String {
    let mut escaped = String::with_capacity(path.len());
    for (index, character) in path.chars().enumerate() {
        if matches!(character, '\\' | '*' | '?' | '[')
            || (index == 0 && matches!(character, '!' | '#'))
        {
            escaped.push('\\');
        }
        escaped.push(character);
    }
    escaped
}

/// `existing`, a `.gitignore`'s content, with `pattern` on a line of its own at the end.
fn with_ignore_pattern(existing: &str, pattern: &str) -> String {
    let separator = if existing.is_empty() || existing.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    format!("{existing}{separator}{pattern}\n")
}

fn add_to_gitignore(worktree_path: &Path, pattern: &str, view: &mut ViewContext) {
    let gitignore_path = worktree_path.join(".gitignore");
    let existing = std::fs::read_to_string(&gitignore_path).unwrap_or_default();
    let written = std::fs::write(&gitignore_path, with_ignore_pattern(&existing, pattern));
    report(view, "Couldn't write .gitignore", written);
    view.actions.push(UiAction::Refresh(Refresh::Status));
}

/// Writes the file as it is in its commit to the temp dir, for the system to open.
fn extract_at_commit(repo: &Repo, file: &CommittedFileChange) -> io::Result<PathBuf> {
    let short_sha: String = file.commitish.chars().take(7).collect();
    let target = std::env::temp_dir()
        .join("gitgud")
        .join(short_sha)
        .join(&file.path);
    let content = repo
        .git()
        .run_bytes(&["show", &format!("{}:{}", file.commitish, file.path)])
        .map_err(|error| io::Error::other(error.to_string()))?;
    if let Some(folder) = target.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(&target, content)?;
    Ok(target)
}

/// Opens a file with the system's default application.
fn open_with_system(path: &Path) -> io::Result<()> {
    let mut command = if cfg!(windows) {
        let mut command = Command::new("cmd");
        command.args(["/C", "start", ""]);
        command
    } else if cfg!(target_os = "macos") {
        Command::new("open")
    } else {
        Command::new("xdg-open")
    };
    spawn_detached(command.arg(path))
}

/// Opens the file manager on the file's folder, the file selected where the system allows it.
fn show_in_folder(path: &Path) -> io::Result<()> {
    if cfg!(windows) {
        let mut command = Command::new("explorer");
        spawn_detached(command.arg(format!("/select,{}", path.display())))
    } else if cfg!(target_os = "macos") {
        spawn_detached(Command::new("open").arg("-R").arg(path))
    } else {
        let uri = file_uri(path);
        let folder = path.parent().unwrap_or(path).to_path_buf();
        // The freedesktop file manager interface selects the file; without one, the folder opens.
        let mut command = Command::new("dbus-send");
        command.args([
            "--session",
            "--print-reply",
            "--dest=org.freedesktop.FileManager1",
            "--type=method_call",
            "/org/freedesktop/FileManager1",
            "org.freedesktop.FileManager1.ShowItems",
            &format!("array:string:{uri}"),
            "string:",
        ]);
        let mut child = command.spawn()?;
        std::thread::spawn(move || {
            let shown = child.wait().is_ok_and(|status| status.success());
            if !shown && let Ok(mut opener) = Command::new("xdg-open").arg(folder).spawn() {
                let _ = opener.wait();
            }
        });
        Ok(())
    }
}

/// Starts the command and reaps it on a thread.
pub fn spawn_detached(command: &mut Command) -> io::Result<()> {
    let mut child = command.spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// `file://` and the path, percent-encoded but its `/` separators.
fn file_uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for byte in path.to_string_lossy().bytes() {
        if byte.is_ascii_alphanumeric() || b"-_.~/".contains(&byte) {
            uri.push(byte as char);
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

#[cfg(test)]
mod tests;
