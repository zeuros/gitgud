//! A folder that isn't in a git repository: offers to create one there with `git init`, then opens it.

use std::path::{Path, PathBuf};

use gitgud_core::repos::{Action, FoundRepository, find_repository};
use gitgud_git::Git;

use super::form::{Footer, Task, error_label, footer, progress_label};
use crate::app::ViewContext;
use crate::toasts::Toast;

pub struct InitRepo {
    folder: PathBuf,
    initializing: Option<Task<Result<FoundRepository, String>>>,
    error: Option<String>,
}

impl InitRepo {
    pub fn new(folder: PathBuf) -> Self {
        Self {
            folder,
            initializing: None,
            error: None,
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, view: &mut ViewContext) -> bool {
        if let Some(result) = self.initializing.as_ref().and_then(Task::result) {
            self.initializing = None;
            match result {
                Ok(found) => {
                    view.toasts.push(Toast::success(format!(
                        "Created a repository in {}",
                        self.folder.display()
                    )));
                    view.act(Action::OpenRepo(found));
                    return true;
                }
                Err(error) => self.error = Some(error),
            }
        }

        ui.label(format!(
            "{} isn't in a git repository. Create one there?",
            self.folder.display()
        ));
        let is_busy = self.initializing.is_some();
        if is_busy {
            progress_label(ui, "Creating the repository…");
        } else if let Some(error) = &self.error {
            error_label(ui, error);
        }
        match footer(ui, "Init", !is_busy) {
            Footer::Cancel => return true,
            Footer::None => return false,
            Footer::Submit => {}
        }
        self.error = None;
        let folder = self.folder.clone();
        self.initializing = Some(Task::spawn(ui.ctx(), move || init_repository(&folder)));
        false
    }
}

/// Runs `git init` in `folder`, then finds the repository it made.
pub fn init_repository(folder: &Path) -> Result<FoundRepository, String> {
    Git::new(folder)
        .run(&["init"])
        .map_err(|error| error.to_string())?;
    find_repository(folder).ok_or_else(|| format!("{} isn't a git repository", folder.display()))
}

#[cfg(test)]
mod tests;
