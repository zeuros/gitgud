//! Renames a remote or changes its URL.

use std::sync::Arc;

use gitgud_core::repos::Refresh;

use super::form::{Footer, Task, error_label, footer, progress_label, run_git};
use crate::app::{UiAction, ViewContext};
use crate::toasts::Toast;

pub struct EditRemote {
    pub remote_name: String,
    new_remote_name: String,
    url: String,
    /// The URL before editing; `None` until read from the repository.
    initial_url: Option<String>,
    /// Ends with the remote's name after saving, and the error that stopped it.
    saving: Option<Task<(String, Result<(), String>)>>,
    error: Option<String>,
}

impl EditRemote {
    pub fn new(remote_name: &str) -> Self {
        Self {
            remote_name: remote_name.into(),
            new_remote_name: remote_name.into(),
            url: String::new(),
            initial_url: None,
            saving: None,
            error: None,
        }
    }

    pub fn title(&self) -> String {
        format!("Edit remote: {}", self.remote_name)
    }

    pub fn show(&mut self, ui: &mut egui::Ui, view: &mut ViewContext) -> bool {
        if let Some((remote_name, result)) = self.saving.as_ref().and_then(Task::result) {
            self.saving = None;
            view.actions
                .push(UiAction::Refresh(Refresh::LogsAndBranches));
            if result.is_ok() {
                view.toasts.push(Toast::success(format!(
                    "Remote {remote_name} updated and reachable"
                )));
                return true;
            }
            self.error = result.err();
            self.remote_name = remote_name;
        }

        let repos = view.repos;
        let Some(repo) = repos.current() else {
            return true;
        };
        let remotes = &repo.data().remotes;
        let is_saving = self.saving.is_some();
        let remote = remotes
            .iter()
            .find(|remote| remote.name == self.remote_name);
        if remote.is_none() && self.initial_url.is_none() {
            error_label(
                ui,
                &format!("Remote \"{}\" does not exist", self.remote_name),
            );
            return footer(ui, "Save", false) == Footer::Cancel;
        }
        let is_first_frame = self.initial_url.is_none();
        if let (true, Some(remote)) = (is_first_frame, remote) {
            self.url = remote.url.clone();
            self.initial_url = Some(remote.url.clone());
        }

        ui.label("Name");
        let name_edit = ui.add_enabled(
            !is_saving,
            egui::TextEdit::singleline(&mut self.new_remote_name).desired_width(f32::INFINITY),
        );
        ui.label("URL");
        let url_edit = ui.add_enabled(
            !is_saving,
            egui::TextEdit::singleline(&mut self.url).desired_width(f32::INFINITY),
        );
        if is_first_frame {
            url_edit.request_focus();
        }

        let new_remote_name = self.new_remote_name.trim().to_string();
        let url = self.url.trim().to_string();
        let is_renamed = new_remote_name != self.remote_name;
        let name_error = if new_remote_name.contains(char::is_whitespace) {
            Some("A remote's name can't hold spaces")
        } else if is_renamed && remotes.iter().any(|remote| remote.name == new_remote_name) {
            Some("A remote has this name already")
        } else {
            None
        };
        if is_saving {
            progress_label(ui, &format!("Fetching {new_remote_name}…"));
        } else if let Some(error) = name_error.or(self.error.as_deref()) {
            error_label(ui, error);
        }
        let can_submit =
            !is_saving && name_error.is_none() && !new_remote_name.is_empty() && !url.is_empty();

        let entered = (name_edit.lost_focus() || url_edit.lost_focus())
            && ui.input(|input| input.key_pressed(egui::Key::Enter));
        let submitted = match footer(ui, "Save", can_submit) {
            Footer::Cancel => return true,
            Footer::Submit => true,
            Footer::None => entered && can_submit,
        };
        if !submitted {
            return false;
        }

        self.error = None;
        let is_url_changed = self.initial_url.as_deref() != Some(url.as_str());
        let remote_name = self.remote_name.clone();
        let git = repo.git();
        let history = Arc::clone(view.history);
        self.saving = Some(Task::spawn(ui.ctx(), move || {
            if is_url_changed
                && let Err(error) =
                    run_git(&git, &history, &["remote", "set-url", &remote_name, &url])
            {
                return (remote_name, Err(error));
            }
            if is_renamed
                && let Err(error) = run_git(
                    &git,
                    &history,
                    &["remote", "rename", &remote_name, &new_remote_name],
                )
            {
                return (remote_name, Err(error));
            }
            let fetched = run_git(&git, &history, &["fetch", &new_remote_name]);
            (new_remote_name, fetched)
        }));
        false
    }
}
