//! Edits the settings, applied as they change with [`crate::app::UiAction::SaveSettings`], as 2.x.
//! Also edits git's identity, global and of the current repository, with `git config`.

use gitgud_core::repos::Refresh;
use gitgud_core::settings::{DEFAULT_EDITOR_COMMAND, Settings};
use gitgud_git::Git;

use crate::app::{UiAction, ViewContext};
use crate::theme;

mod theme_cards;

/// `user.name` and `user.email` in one config file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    pub name: String,
    pub email: String,
}

#[derive(Default)]
pub struct SettingsDialog {
    /// The settings being edited; read from the app's when first drawn.
    draft: Option<Settings>,
    /// The last settings applied, to apply only changes.
    applied: Settings,
    /// The git binary path being typed, applied once it runs git.
    git_binary_path: String,
    /// `git --version` of the binary path, or why it isn't git.
    git_version: Option<Result<String, String>>,
    global_identity: Identity,
    local_identity: Identity,
    /// As read from git, to write only what changed.
    saved_global_identity: Identity,
    saved_local_identity: Identity,
}

impl SettingsDialog {
    /// At most 80% of the window high, scrolling past it.
    pub fn show(&mut self, ui: &mut egui::Ui, view: &mut ViewContext) -> bool {
        let max_height = ui.ctx().content_rect().height() * 0.8 - ui.min_rect().height();
        egui::ScrollArea::vertical()
            .max_height(max_height)
            .min_scrolled_height(max_height)
            .auto_shrink([false, true])
            .show(ui, |ui| self.fields(ui, view))
            .inner
    }

    fn fields(&mut self, ui: &mut egui::Ui, view: &mut ViewContext) -> bool {
        let repo_git = view.repos.current().map(|repo| repo.git());
        if self.draft.is_none() {
            self.load(view.settings, repo_git.as_ref());
        }
        let Some(draft) = &mut self.draft else {
            return true;
        };
        let palette = theme::palette(ui);

        section(ui, "General");
        ui.label("Theme");
        theme_cards::show(ui, &mut draft.theme);
        ui.label("Auto-fetch interval (seconds)");
        ui.add(egui::DragValue::new(&mut draft.auto_fetch_interval_seconds).range(10..=3600));
        ui.label("Commits shown in the log");
        ui.add(
            egui::DragValue::new(&mut draft.log_commit_count)
                .range(100..=100_000)
                .speed(10),
        );

        section(ui, "Git");
        ui.horizontal(|ui| {
            ui.label("Git binary path");
            match &self.git_version {
                Some(Ok(version)) => {
                    ui.weak(format!("— {version}"));
                }
                Some(Err(error)) => {
                    ui.colored_label(palette.danger, format!("— {error}"));
                }
                None => {}
            }
        });
        let git_path_field = ui.add(
            egui::TextEdit::singleline(&mut self.git_binary_path)
                .hint_text("git")
                .desired_width(f32::INFINITY),
        );
        ui.horizontal(|ui| {
            ui.label("Editor command");
            ui.weak("— {file} and {line} are replaced");
        });
        ui.add(
            egui::TextEdit::singleline(&mut draft.editor_command)
                .hint_text(DEFAULT_EDITOR_COMMAND)
                .desired_width(f32::INFINITY),
        );
        if !draft.skipped_confirmations.is_empty()
            && ui.button("Show skipped confirmations again").clicked()
        {
            draft.skipped_confirmations.clear();
        }

        section(ui, "Identity");
        let mut identity_done = identity_fields(ui, "global", &mut self.global_identity, None);
        if repo_git.is_some() {
            let placeholder = self.global_identity.clone();
            identity_done |= identity_fields(
                ui,
                "local repo",
                &mut self.local_identity,
                Some(&placeholder),
            );
        }
        ui.add_space(8.0);

        if git_path_field.lost_focus() {
            self.apply_git_binary_path(view);
        }
        if identity_done {
            self.apply_identity(view, repo_git.is_some());
        }
        self.apply_settings(view);
        false
    }

    /// Applies what is still being typed; called as the dialog closes.
    pub fn close(&mut self, view: &mut ViewContext) {
        let has_repo = view.repos.current().is_some();
        self.apply_git_binary_path(view);
        self.apply_identity(view, has_repo);
        self.apply_settings(view);
    }

    fn load(&mut self, settings: &Settings, repo_git: Option<&Git>) {
        self.git_version = Some(git_version(&settings.git_binary_path));
        let global_git = repo_git
            .cloned()
            .unwrap_or_else(|| Git::new(std::env::temp_dir()));
        self.global_identity = read_identity(&global_git, "--global");
        self.local_identity = repo_git
            .map(|git| read_identity(git, "--local"))
            .unwrap_or_default();
        self.saved_global_identity = self.global_identity.clone();
        self.saved_local_identity = self.local_identity.clone();
        self.git_binary_path = settings.git_binary_path.clone();
        self.applied = settings.clone();
        self.draft = Some(settings.clone());
    }

    /// Sends the draft once it differs from the last applied settings.
    fn apply_settings(&mut self, view: &mut ViewContext) {
        let Some(draft) = &self.draft else {
            return;
        };
        let mut settings = draft.clone();
        if settings.editor_command.trim().is_empty() {
            settings.editor_command = DEFAULT_EDITOR_COMMAND.into();
        }
        if settings != self.applied {
            self.applied = settings.clone();
            view.actions
                .push(UiAction::SaveSettings(Box::new(settings)));
        }
    }

    /// Takes the typed git binary path if it runs git, else puts the previous one back.
    fn apply_git_binary_path(&mut self, view: &mut ViewContext) {
        let Some(draft) = &mut self.draft else {
            return;
        };
        let typed = self.git_binary_path.trim().to_string();
        if typed == draft.git_binary_path {
            return;
        }
        let version = git_version(&typed);
        if typed.is_empty() || version.is_err() {
            view.toasts.push(crate::toasts::Toast::error(
                "The git binary path doesn't run git: kept the previous one",
            ));
            self.git_binary_path = draft.git_binary_path.clone();
            self.git_version = Some(git_version(&draft.git_binary_path));
            return;
        }
        draft.git_binary_path = typed;
        self.git_version = Some(version);
    }

    /// Writes the identity fields that changed with `git config`.
    fn apply_identity(&mut self, view: &mut ViewContext, has_repo: bool) {
        let mut commands = identity_commands(
            "--global",
            &self.saved_global_identity,
            &self.global_identity,
        );
        if has_repo {
            commands.extend(identity_commands(
                "--local",
                &self.saved_local_identity,
                &self.local_identity,
            ));
        }
        self.saved_global_identity = trimmed(&self.global_identity);
        self.saved_local_identity = trimmed(&self.local_identity);
        for args in commands {
            view.actions.push(UiAction::Git {
                args,
                refresh: Refresh::LogsAndBranches,
            });
        }
    }
}

fn trimmed(identity: &Identity) -> Identity {
    Identity {
        name: identity.name.trim().to_string(),
        email: identity.email.trim().to_string(),
    }
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(8.0);
    ui.strong(title);
    ui.separator();
}

/// Name and email fields; local ones show the global value they fall back to. Returns whether one lost focus.
fn identity_fields(
    ui: &mut egui::Ui,
    scope: &str,
    identity: &mut Identity,
    fallback: Option<&Identity>,
) -> bool {
    let hint = |value: &str| match fallback {
        Some(_) => format!("Same as global ({value})"),
        None => String::new(),
    };
    let fallback = fallback.cloned().unwrap_or_default();
    ui.label(format!("User name ({scope})"));
    let name_field = ui.add(
        egui::TextEdit::singleline(&mut identity.name)
            .hint_text(hint(&fallback.name))
            .desired_width(f32::INFINITY),
    );
    ui.label(format!("Email ({scope})"));
    let email_field = ui.add(
        egui::TextEdit::singleline(&mut identity.email)
            .hint_text(hint(&fallback.email))
            .desired_width(f32::INFINITY),
    );
    name_field.lost_focus() || email_field.lost_focus()
}

/// `git --version` run with `git_binary_path`.
fn git_version(git_binary_path: &str) -> Result<String, String> {
    let git = Git {
        cwd: std::env::temp_dir(),
        bin: git_binary_path.trim().to_string(),
    };
    match git.run(&["--version"]) {
        Ok(version) if version.starts_with("git version") => Ok(version.trim().to_string()),
        _ => Err("not a git executable".into()),
    }
}

/// An unset key reads as empty.
fn read_identity(git: &Git, scope: &str) -> Identity {
    let read = |key: &str| {
        git.run(&["config", scope, key])
            .map(|value| value.trim().to_string())
            .unwrap_or_default()
    };
    Identity {
        name: read("user.name"),
        email: read("user.email"),
    }
}

/// The `git config` commands turning `saved` into `edited` in `scope`: an emptied global value is kept, an emptied
/// local one unset.
pub fn identity_commands(scope: &str, saved: &Identity, edited: &Identity) -> Vec<Vec<String>> {
    [
        ("user.name", &saved.name, &edited.name),
        ("user.email", &saved.email, &edited.email),
    ]
    .into_iter()
    .filter_map(|(key, saved_value, edited_value)| {
        let value = edited_value.trim();
        if value == saved_value {
            return None;
        }
        let args: Vec<&str> = match (value.is_empty(), scope) {
            (false, _) => vec!["config", scope, key, value],
            (true, "--local") => vec!["config", scope, "--unset", key],
            (true, _) => return None,
        };
        Some(args.into_iter().map(String::from).collect())
    })
    .collect()
}

#[cfg(test)]
mod tests;
