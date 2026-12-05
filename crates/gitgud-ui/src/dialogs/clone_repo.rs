//! Clones a repository and opens it in a tab.

use std::path::{Path, PathBuf};

use gitgud_core::repos::{Action, FoundRepository, find_repository};
use gitgud_git::Git;

use super::form::{Footer, Task, error_label, footer, progress_label};
use crate::app::ViewContext;
use crate::fonts;
use crate::toasts::Toast;

#[derive(Default)]
pub struct CloneRepo {
    url: String,
    /// The folder the repository's folder goes in.
    parent_folder: String,
    repo_name: String,
    /// Whether the user typed the name, so the URL no longer sets it.
    is_repo_name_edited: bool,
    is_initialized: bool,
    picking_folder: Option<Task<Option<PathBuf>>>,
    /// Clones, or only looks up an existing clone, then finds its repository.
    opening: Option<Task<Result<FoundRepository, String>>>,
    error: Option<String>,
}

impl CloneRepo {
    pub fn show(&mut self, ui: &mut egui::Ui, view: &mut ViewContext) -> bool {
        if let Some(result) = self.opening.as_ref().and_then(Task::result) {
            self.opening = None;
            match result {
                Ok(found) => {
                    view.toasts
                        .push(Toast::success(format!("Opened {}", self.repo_name.trim())));
                    view.act(Action::OpenRepo(found));
                    return true;
                }
                Err(error) => self.error = Some(error),
            }
        }
        if let Some(picked) = self.picking_folder.as_ref().and_then(Task::result) {
            self.picking_folder = None;
            if let Some(folder) = picked {
                self.parent_folder = folder.to_string_lossy().into_owned();
            }
        }

        let is_first_frame = !self.is_initialized;
        if is_first_frame {
            self.is_initialized = true;
            if let Some(parent) = view.repos.current().and_then(|repo| repo.id.parent()) {
                self.parent_folder = parent.to_string_lossy().into_owned();
            }
        }

        let is_busy = self.opening.is_some();
        ui.label("Repository URL");
        let url_edit = ui.add_enabled(
            !is_busy,
            egui::TextEdit::singleline(&mut self.url)
                .hint_text("https://github.com/user/repo.git")
                .desired_width(f32::INFINITY),
        );
        if is_first_frame {
            url_edit.request_focus();
        }
        if url_edit.changed() && !self.is_repo_name_edited {
            self.repo_name = repo_name_of(&self.url).unwrap_or_default().to_string();
        }

        ui.label("Target directory");
        ui.horizontal(|ui| {
            let browse = ui.add_enabled(
                !is_busy && self.picking_folder.is_none(),
                egui::Button::new(format!("{}  Browse", fonts::FOLDER_OPEN)),
            );
            ui.add_enabled(
                !is_busy,
                egui::TextEdit::singleline(&mut self.parent_folder)
                    .desired_width(ui.available_width() - browse.rect.width()),
            );
            if browse.clicked() {
                self.picking_folder = Some(Task::spawn(ui.ctx(), || {
                    rfd::FileDialog::new().set_title("Clone into").pick_folder()
                }));
            }
        });

        ui.label("Repository name");
        let name_edit = ui.add_enabled(
            !is_busy,
            egui::TextEdit::singleline(&mut self.repo_name).desired_width(f32::INFINITY),
        );
        if name_edit.changed() {
            self.is_repo_name_edited = !self.repo_name.is_empty();
        }

        let url = self.url.trim().to_string();
        let parent_folder = PathBuf::from(self.parent_folder.trim());
        let repo_name = self.repo_name.trim().to_string();
        let repo_path = parent_folder.join(&repo_name);
        let is_ready = !self.parent_folder.trim().is_empty() && !repo_name.is_empty();
        let exists = is_ready && repo_path.join(".git").exists();
        if is_ready {
            let mut text = format!("→ {}", repo_path.display());
            if exists {
                text.push_str("  (already exists)");
            }
            ui.weak(text);
        }
        if is_busy {
            progress_label(
                ui,
                &if exists {
                    format!("Opening {repo_name}…")
                } else {
                    format!("Cloning {url}…")
                },
            );
        } else if let Some(error) = &self.error {
            error_label(ui, error);
        }

        let (submit_label, can_submit) = if exists {
            ("Open", !is_busy)
        } else {
            ("Clone", !is_busy && is_ready && !url.is_empty())
        };
        match footer(ui, submit_label, can_submit) {
            Footer::Cancel => return true,
            Footer::None => return false,
            Footer::Submit => {}
        }

        self.error = None;
        self.opening = Some(Task::spawn(ui.ctx(), move || {
            if !exists {
                clone(&url, &parent_folder, &repo_name)?;
            }
            find_repository(&repo_path)
                .ok_or_else(|| format!("{} isn't a git repository", repo_path.display()))
        }));
        false
    }
}

fn clone(url: &str, parent_folder: &Path, repo_name: &str) -> Result<(), String> {
    if !parent_folder.is_dir() {
        return Err(format!("{} isn't a folder", parent_folder.display()));
    }
    // Spawned on its own rather than in a shell pool kept for this folder.
    Git::new(parent_folder)
        .run_with_env(&["clone", "--", url, repo_name], &[] as &[(&str, &str)])
        .map(|_| ())
        .map_err(|error| error.to_string())
}

/// The repository's name in its URL: `https://host/user/repo.git` or `git@host:repo` give `repo`.
fn repo_name_of(url: &str) -> Option<&str> {
    let path = url.trim().trim_end_matches('/');
    let last = path.rsplit(['/', ':', '\\']).next()?;
    let name = last.strip_suffix(".git").unwrap_or(last);
    (!name.is_empty()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_repository_is_named_after_the_url() {
        assert_eq!(
            repo_name_of("https://github.com/user/repo.git"),
            Some("repo")
        );
        assert_eq!(repo_name_of("https://github.com/user/repo/"), Some("repo"));
        assert_eq!(repo_name_of("git@github.com:user/repo.git"), Some("repo"));
        assert_eq!(repo_name_of("git@host:repo.git"), Some("repo"));
        assert_eq!(repo_name_of("/srv/git/project"), Some("project"));
        assert_eq!(repo_name_of(""), None);
    }
}
