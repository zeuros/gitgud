//! Adds a remote: name and URL.

use std::sync::Arc;

use gitgud_core::repos::Refresh;

use super::form::{Footer, Task, error_label, footer, progress_label, run_git};
use crate::app::{UiAction, ViewContext};
use crate::toasts::Toast;

#[derive(Default)]
pub struct AddRemote {
    remote_name: String,
    url: String,
    is_initialized: bool,
    adding: Option<Task<Result<(), String>>>,
    error: Option<String>,
}

impl AddRemote {
    pub fn show(&mut self, ui: &mut egui::Ui, view: &mut ViewContext) -> bool {
        if let Some(result) = self.adding.as_ref().and_then(Task::result) {
            self.adding = None;
            view.actions
                .push(UiAction::Refresh(Refresh::LogsAndBranches));
            match result {
                Ok(()) => {
                    view.toasts.push(Toast::success(format!(
                        "Remote {} added and fetched",
                        self.remote_name.trim()
                    )));
                    return true;
                }
                Err(error) => self.error = Some(error),
            }
        }

        let repos = view.repos;
        let Some(repo) = repos.current() else {
            return true;
        };
        let remote_names: Vec<&str> = repo
            .data()
            .remotes
            .iter()
            .map(|remote| remote.name.as_str())
            .collect();
        let is_first_frame = !self.is_initialized;
        if is_first_frame {
            self.is_initialized = true;
            if remote_names.is_empty() {
                self.remote_name = "origin".into();
            }
        }

        let is_adding = self.adding.is_some();
        ui.label("Name");
        let name_edit = ui.add_enabled(
            !is_adding,
            egui::TextEdit::singleline(&mut self.remote_name).desired_width(f32::INFINITY),
        );
        ui.label("URL");
        let url_edit = ui.add_enabled(
            !is_adding,
            egui::TextEdit::singleline(&mut self.url)
                .hint_text("https://github.com/user/repo.git")
                .desired_width(f32::INFINITY),
        );
        if is_first_frame {
            if self.remote_name.is_empty() {
                name_edit.request_focus();
            } else {
                url_edit.request_focus();
            }
        }

        let remote_name = self.remote_name.trim().to_string();
        let url = self.url.trim().to_string();
        let name_error = remote_name_error(&remote_name, &remote_names);
        if is_adding {
            progress_label(ui, &format!("Fetching {remote_name}…"));
        } else if let Some(error) = name_error.or(self.error.as_deref()) {
            error_label(ui, error);
        }
        let can_submit =
            !is_adding && name_error.is_none() && !remote_name.is_empty() && !url.is_empty();

        let entered = (name_edit.lost_focus() || url_edit.lost_focus())
            && ui.input(|input| input.key_pressed(egui::Key::Enter));
        let submitted = match footer(ui, "Add", can_submit) {
            Footer::Cancel => return true,
            Footer::Submit => true,
            Footer::None => entered && can_submit,
        };
        if submitted {
            self.error = None;
            let git = repo.git();
            let history = Arc::clone(view.history);
            self.adding = Some(Task::spawn(ui.ctx(), move || {
                run_git(&git, &history, &["remote", "add", &remote_name, &url])?;
                // An unreachable remote is removed again; the dialog stays open to fix its URL.
                run_git(&git, &history, &["fetch", &remote_name]).inspect_err(|_| {
                    let _ = run_git(&git, &history, &["remote", "remove", &remote_name]);
                })
            }));
        }
        false
    }
}

/// Why `name` can't name a new remote; an empty one just isn't ready yet.
fn remote_name_error(name: &str, remote_names: &[&str]) -> Option<&'static str> {
    if name.contains(char::is_whitespace) {
        Some("A remote's name can't hold spaces")
    } else if remote_names.contains(&name) {
        Some("A remote has this name already")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remote_name_is_one_new_word() {
        assert_eq!(remote_name_error("upstream", &["origin"]), None);
        assert!(remote_name_error("my fork", &[]).is_some());
        assert!(remote_name_error("origin", &["origin"]).is_some());
    }
}
