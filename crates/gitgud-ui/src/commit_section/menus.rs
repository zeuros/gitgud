//! The file rows' context menus, and the confirmation they and the log's menu ask before a destructive command.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use egui::{Button, Id, Modal, RichText};
use gitgud_core::repos::{Refresh, Repo};
use gitgud_git::commit::{CommittedFileChange, FileStatus};
use gitgud_git::permalink::{permalink, remote_web_url};
use gitgud_git::status::{FileStatusKind, WorkingDirectoryFileChange};

use super::working_tree::FileList;
use crate::app::{UiAction, ViewContext};
use crate::theme;
use crate::toasts::Toast;

const PENDING_CONFIRMATION_ID: &str = "menus-pending-confirmation";

/// A git command run once the user confirms it.
#[derive(Clone, Debug, PartialEq)]
pub struct Confirmation {
    pub title: String,
    pub message: String,
    pub button_label: String,
    pub args: Vec<String>,
    pub refresh: Refresh,
}

pub fn ask_confirmation(ctx: &egui::Context, confirmation: Confirmation) {
    ctx.data_mut(|data| data.insert_temp(Id::unique(PENDING_CONFIRMATION_ID), confirmation));
}

/// The modal of a pending confirmation; the commit section draws it once a pass.
pub fn show_confirmation(ui: &egui::Ui, view: &mut ViewContext) {
    let pending_id = Id::unique(PENDING_CONFIRMATION_ID);
    let Some(pending) = ui.data(|data| data.get_temp::<Confirmation>(pending_id)) else {
        return;
    };
    let palette = theme::palette(ui);
    let mut is_confirmed = false;
    let mut is_cancelled = false;
    let modal = Modal::new(Id::unique("menus-confirmation-modal")).show(ui.ctx(), |ui| {
        ui.set_max_width(400.0);
        ui.heading(&pending.title);
        ui.label(&pending.message);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let confirm = Button::new(RichText::new(&pending.button_label).color(palette.danger));
            is_confirmed = ui.add(confirm).clicked();
            is_cancelled = ui.button("Cancel").clicked();
        });
    });
    if !is_confirmed && !is_cancelled && !modal.should_close() {
        return;
    }

    ui.data_mut(|data| data.remove::<Confirmation>(pending_id));
    if is_confirmed {
        let arg_refs: Vec<&str> = pending.args.iter().map(String::as_str).collect();
        view.git(&arg_refs, pending.refresh);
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

/// A working tree file's menu: stage or unstage, discard, ignore, open and copy its path.
pub fn working_tree_file_menu(
    response: &egui::Response,
    repo: &Repo,
    file: &WorkingDirectoryFileChange,
    list: FileList,
    view: &mut ViewContext,
) {
    response.context_menu(|ui| {
        let file_name = file_name(&file.path);
        let (label, args) = match list {
            FileList::Conflicted => ("Mark resolved", vec!["add", "--", &file.path]),
            FileList::Unstaged => ("Stage", vec!["add", "--", &file.path]),
            FileList::Staged => {
                let mut args = vec!["reset", "-q", "--", file.path.as_str()];
                args.extend(file.old_path.as_deref());
                ("Unstage", args)
            }
        };
        if ui.button(label).clicked() {
            view.git(&args, Refresh::Status);
        }
        if list == FileList::Unstaged && ui.button("Discard changes…").clicked() {
            ask_confirmation(
                ui.ctx(),
                Confirmation {
                    title: format!("Discard changes to {file_name}?"),
                    message: "The changes not staged are lost: this can't be undone.".into(),
                    button_label: "Discard".into(),
                    args: discard_args(file),
                    refresh: Refresh::Status,
                },
            );
        }
        if file.kind == FileStatusKind::Untracked {
            ui.menu_button("Ignore", |ui| {
                for (label, pattern) in ignore_patterns(&file.path) {
                    if ui.button(label).clicked() {
                        add_to_gitignore(repo.cwd(), &pattern, view);
                    }
                }
            });
        }
        ui.separator();

        let full_path = repo.cwd().join(&file.path);
        if file.kind != FileStatusKind::Deleted && ui.button("Open file").clicked() {
            report(view, "Couldn't open the file", open_with_system(&full_path));
        }
        if ui.button("Show in folder").clicked() {
            report(view, "Couldn't show the folder", show_in_folder(&full_path));
        }
        if ui.button("Copy file path").clicked() {
            copy(ui, view, full_path.display().to_string(), "Path");
        }
        if ui.button("Copy relative path").clicked() {
            copy(ui, view, file.path.clone(), "Path");
        }
    });
}

/// A committed file's menu: open or restore it as it is in the commit, copy its path or link, show it.
pub fn committed_file_menu(
    response: &egui::Response,
    repo: &Repo,
    file: &CommittedFileChange,
    view: &mut ViewContext,
) {
    response.context_menu(|ui| {
        let file_name = file_name(&file.path);
        let short_sha: String = file.commitish.chars().take(7).collect();
        if file.status != FileStatus::Deleted {
            if ui.button("Open file at this commit").clicked() {
                report(
                    view,
                    "Couldn't open the file",
                    extract_at_commit(repo, file).and_then(|path| open_with_system(&path)),
                );
            }
            if ui.button("Restore file from this commit…").clicked() {
                ask_confirmation(
                    ui.ctx(),
                    Confirmation {
                        title: format!("Restore {file_name}?"),
                        message: format!(
                            "The file is overwritten with its content at {short_sha} and staged. \
                             Uncommitted changes to it are lost."
                        ),
                        button_label: "Restore".into(),
                        args: ["checkout", &file.commitish, "--", &file.path]
                            .map(String::from)
                            .to_vec(),
                        refresh: Refresh::Status,
                    },
                );
            }
            ui.separator();
        }

        let full_path = repo.cwd().join(&file.path);
        if ui.button("Copy file path").clicked() {
            copy(ui, view, full_path.display().to_string(), "Path");
        }
        if ui.button("Copy relative path").clicked() {
            copy(ui, view, file.path.clone(), "Path");
        }
        if let Some(web_url) = repo_web_url(repo)
            && ui.button("Copy link to file").clicked()
        {
            let link = permalink(&web_url, &file.commitish, &file.path, 1, 1);
            let without_line = link.split('#').next().unwrap_or_default().to_string();
            copy(ui, view, without_line, "Link");
        }
        if ui.button("Show in folder").clicked() {
            if full_path.exists() {
                report(view, "Couldn't show the folder", show_in_folder(&full_path));
            } else {
                view.toasts.push(Toast::warning(format!(
                    "{file_name} no longer exists in the working tree"
                )));
            }
        }
    });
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

/// Restores an unstaged file from the index, or deletes it when untracked.
fn discard_args(file: &WorkingDirectoryFileChange) -> Vec<String> {
    let args: &[&str] = if file.kind == FileStatusKind::Untracked {
        &["clean", "-f", "--", &file.path]
    } else {
        &["checkout", "--", &file.path]
    };
    args.iter().map(|arg| arg.to_string()).collect()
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
fn spawn_detached(command: &mut Command) -> io::Result<()> {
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
mod tests {
    use super::*;

    fn file(path: &str, kind: FileStatusKind) -> WorkingDirectoryFileChange {
        WorkingDirectoryFileChange {
            path: path.into(),
            kind,
            old_path: None,
            staged: false,
            unmerged: None,
        }
    }

    #[test]
    fn discards_from_the_index_or_deletes_an_untracked_file() {
        assert_eq!(
            discard_args(&file("a.rs", FileStatusKind::Modified)),
            ["checkout", "--", "a.rs"]
        );
        assert_eq!(
            discard_args(&file("new.rs", FileStatusKind::Untracked)),
            ["clean", "-f", "--", "new.rs"]
        );
    }

    #[test]
    fn offers_the_file_its_extension_and_its_folder() {
        assert_eq!(
            ignore_patterns("logs/out.log"),
            [
                ("Ignore this file".to_string(), "/logs/out.log".to_string()),
                ("Ignore all .log files".to_string(), "*.log".to_string()),
                ("Ignore logs/".to_string(), "/logs/".to_string()),
            ]
        );
        assert_eq!(ignore_patterns(".env").len(), 1);
    }

    #[test]
    fn escapes_gitignore_syntax() {
        assert_eq!(escape_ignore_pattern("!a[1]*.txt"), "\\!a\\[1]\\*.txt");
        assert_eq!(escape_ignore_pattern("#notes"), "\\#notes");
        assert_eq!(escape_ignore_pattern("a#b"), "a#b");
    }

    #[test]
    fn appends_the_pattern_on_its_own_line() {
        assert_eq!(with_ignore_pattern("", "/a"), "/a\n");
        assert_eq!(with_ignore_pattern("b\n", "/a"), "b\n/a\n");
        assert_eq!(with_ignore_pattern("b", "/a"), "b\n/a\n");
    }

    #[test]
    fn encodes_file_uris() {
        assert_eq!(
            file_uri(Path::new("/home/me/my file#1.txt")),
            "file:///home/me/my%20file%231.txt"
        );
    }
}
