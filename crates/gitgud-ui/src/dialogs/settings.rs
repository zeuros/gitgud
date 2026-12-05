//! Edits the settings; saving sends [`crate::app::UiAction::SaveSettings`].
//! Also edits git's identity, global and of the current repository, with `git config`.

use gitgud_core::repos::Refresh;
use gitgud_core::settings::{DEFAULT_EDITOR_COMMAND, Settings, Theme};
use gitgud_git::Git;

use crate::app::{UiAction, ViewContext};
use crate::theme;

const THEMES: [(Theme, &str); 3] = [
    (Theme::System, "System"),
    (Theme::Light, "Light"),
    (Theme::Dark, "Dark"),
];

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
    /// `git --version` of the binary path, or why it isn't git.
    git_version: Option<Result<String, String>>,
    global_identity: Identity,
    local_identity: Identity,
    /// As read from git, to write only what changed.
    saved_global_identity: Identity,
    saved_local_identity: Identity,
}

impl SettingsDialog {
    pub fn show(&mut self, ui: &mut egui::Ui, view: &mut ViewContext) -> bool {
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
        ui.horizontal(|ui| {
            for (theme_value, label) in THEMES {
                ui.selectable_value(&mut draft.theme, theme_value, label);
            }
        });
        ui.label("Zoom");
        let mut zoom_percent = (draft.zoom_factor * 100.0).round() as u32;
        if ui
            .add(
                egui::Slider::new(&mut zoom_percent, 70..=150)
                    .step_by(10.0)
                    .suffix(" %"),
            )
            .changed()
        {
            draft.zoom_factor = f64::from(zoom_percent) / 100.0;
        }
        ui.label("Auto-fetch interval (seconds)");
        ui.add(egui::DragValue::new(&mut draft.auto_fetch_interval_seconds).range(10..=3600));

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
            egui::TextEdit::singleline(&mut draft.git_binary_path)
                .hint_text("git")
                .desired_width(f32::INFINITY),
        );
        if git_path_field.lost_focus() {
            self.git_version = Some(git_version(&draft.git_binary_path));
        }
        ui.horizontal(|ui| {
            ui.label("Editor command");
            ui.weak("— {file} and {line} are replaced");
        });
        ui.add(
            egui::TextEdit::singleline(&mut draft.editor_command)
                .hint_text(DEFAULT_EDITOR_COMMAND)
                .desired_width(f32::INFINITY),
        );

        section(ui, "Worktree agents' commits");
        ui.checkbox(&mut draft.agent_uses_gitmoji, "Gitmoji");
        ui.checkbox(
            &mut draft.agent_uses_conventional_commits,
            "Conventional Commits",
        );

        section(ui, "Identity");
        identity_fields(ui, "global", &mut self.global_identity, None);
        if repo_git.is_some() {
            let placeholder = self.global_identity.clone();
            identity_fields(
                ui,
                "local repo",
                &mut self.local_identity,
                Some(&placeholder),
            );
        }
        ui.add_space(8.0);

        let mut is_done = false;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Save").clicked() {
                self.save(view, repo_git.is_some());
                is_done = true;
            }
            if ui.button("Cancel").clicked() {
                is_done = true;
            }
        });
        is_done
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
        self.draft = Some(settings.clone());
    }

    fn save(&mut self, view: &mut ViewContext, has_repo: bool) {
        let Some(mut draft) = self.draft.take() else {
            return;
        };
        draft.git_binary_path = draft.git_binary_path.trim().to_string();
        if draft.git_binary_path.is_empty() || git_version(&draft.git_binary_path).is_err() {
            view.toasts.push(crate::toasts::Toast::error(
                "The git binary path doesn't run git: kept the previous one",
            ));
            draft.git_binary_path = view.settings.git_binary_path.clone();
        }
        if draft.editor_command.trim().is_empty() {
            draft.editor_command = DEFAULT_EDITOR_COMMAND.into();
        }
        view.actions.push(UiAction::SaveSettings(Box::new(draft)));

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
        for args in commands {
            view.actions.push(UiAction::Git {
                args,
                refresh: Refresh::LogsAndBranches,
            });
        }
    }
}

fn section(ui: &mut egui::Ui, title: &str) {
    ui.add_space(8.0);
    ui.strong(title);
    ui.separator();
}

/// Name and email fields; local ones show the global value they fall back to.
fn identity_fields(
    ui: &mut egui::Ui,
    scope: &str,
    identity: &mut Identity,
    fallback: Option<&Identity>,
) {
    let hint = |value: &str| match fallback {
        Some(_) => format!("Same as global ({value})"),
        None => String::new(),
    };
    let fallback = fallback.cloned().unwrap_or_default();
    ui.label(format!("User name ({scope})"));
    ui.add(
        egui::TextEdit::singleline(&mut identity.name)
            .hint_text(hint(&fallback.name))
            .desired_width(f32::INFINITY),
    );
    ui.label(format!("Email ({scope})"));
    ui.add(
        egui::TextEdit::singleline(&mut identity.email)
            .hint_text(hint(&fallback.email))
            .desired_width(f32::INFINITY),
    );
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
mod tests {
    use super::*;

    fn identity(name: &str, email: &str) -> Identity {
        Identity {
            name: name.into(),
            email: email.into(),
        }
    }

    #[test]
    fn writes_only_what_changed() {
        let commands = identity_commands(
            "--global",
            &identity("Ada", "ada@example.com"),
            &identity(" Ada Lovelace ", "ada@example.com"),
        );
        assert_eq!(
            commands,
            [["config", "--global", "user.name", "Ada Lovelace"]]
        );
    }

    #[test]
    fn unsets_an_emptied_local_value_and_keeps_a_global_one() {
        let saved = identity("Ada", "ada@example.com");
        let emptied = identity("", "ada@example.com");
        assert_eq!(
            identity_commands("--local", &saved, &emptied),
            [["config", "--local", "--unset", "user.name"]]
        );
        assert!(identity_commands("--global", &saved, &emptied).is_empty());
    }

    #[test]
    fn a_missing_binary_is_not_git() {
        assert!(git_version("/nonexistent/git").is_err());
        assert!(git_version("git").is_ok());
    }
}
