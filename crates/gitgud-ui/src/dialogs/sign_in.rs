//! Asks for a username and password when git fails to authenticate, then runs the command again.
//!
//! The credential reaches git through the credential helper (`GITGUD_CREDENTIAL_*`); git saves it in the keyring once
//! the server accepts it, and erases a rejected one, so failing again opens the dialog again.

use egui::RichText;
use gitgud_core::repos::Refresh;
use gitgud_git::credential::{GitCredential, authentication_failure, credential_env, host_help};

use crate::app::{UiAction, ViewContext};
use crate::theme;

/// Why the dialog asks again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The server rejected the credential git sent.
    Rejected,
    /// The server knew the credential but refused what git asked (HTTP 403).
    Forbidden,
}

pub struct SignIn {
    pub server_url: String,
    pub username: String,
    /// The git action to run again with the credential.
    pub args: Vec<String>,
    pub refresh: Refresh,
    pub password: String,
    pub reason: Option<Reason>,
    is_focused: bool,
}

impl SignIn {
    pub fn new(
        server_url: &str,
        username: Option<&str>,
        args: Vec<String>,
        refresh: Refresh,
    ) -> Self {
        Self {
            server_url: server_url.into(),
            username: username.unwrap_or_default().into(),
            args,
            refresh,
            password: String::new(),
            reason: None,
            is_focused: false,
        }
    }

    pub fn title(&self) -> String {
        let host = url_host(&self.server_url).unwrap_or(&self.server_url);
        format!("Sign in to {host}")
    }

    pub fn show(&mut self, ui: &mut egui::Ui, view: &mut ViewContext) -> bool {
        let palette = theme::palette(ui);
        match self.reason {
            Some(Reason::Rejected) => {
                ui.colored_label(
                    palette.danger,
                    "The server rejected this username or password",
                );
            }
            Some(Reason::Forbidden) => {
                ui.colored_label(
                    palette.danger,
                    "The server refused: this account or token isn't allowed to do that here. \
                     Pushing needs a token with write access",
                );
            }
            None => {}
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("Git needs a username and password for");
            ui.label(RichText::new(&self.server_url).strong());
        });
        ui.add_space(8.0);

        let help = host_help(&self.server_url);
        ui.label("Username");
        let username_field =
            ui.add(egui::TextEdit::singleline(&mut self.username).desired_width(f32::INFINITY));
        ui.label("Password or token");
        let password_field = ui.add(
            egui::TextEdit::singleline(&mut self.password)
                .password(true)
                .desired_width(f32::INFINITY),
        );
        if !self.is_focused {
            // The first field left to fill.
            if self.username.is_empty() {
                username_field.request_focus();
            } else {
                password_field.request_focus();
            }
            self.is_focused = true;
        }
        ui.horizontal_wrapped(|ui| {
            ui.small(
                "GitHub, GitLab, Bitbucket and most hosts take a personal access token here, \
                 not the account's password.",
            );
            if let Some(token_page_url) = help.token_page_url {
                ui.hyperlink_to(RichText::new("Get a token").small(), token_page_url);
            }
        });
        ui.small("Saved in the system's keyring once the server accepts it");
        ui.horizontal_wrapped(|ui| {
            ui.small(
                "Tip: an SSH remote (git@host:owner/repo.git) never asks for a password once your key is set up.",
            );
            ui.hyperlink_to(RichText::new("Set up SSH").small(), help.ssh_guide_url);
        });
        ui.add_space(8.0);

        let can_sign_in = !self.username.is_empty() && !self.password.is_empty();
        let entered =
            password_field.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        let mut is_done = false;
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let sign_in = ui.add_enabled(can_sign_in, egui::Button::new("Sign in"));
            if ui.button("Cancel").clicked() {
                is_done = true;
            }
            if sign_in.clicked() || (entered && can_sign_in) {
                view.actions.push(self.retry());
                is_done = true;
            }
        });
        is_done
    }

    /// The git action again, with the credential handed to the credential helper.
    pub fn retry(&self) -> UiAction {
        let credential = GitCredential {
            username: self.username.clone(),
            password: self.password.clone(),
        };
        UiAction::GitWithEnv {
            args: self.args.clone(),
            refresh: self.refresh,
            env: credential_env(&self.server_url, &credential)
                .into_iter()
                .map(|(key, value)| (key.to_string(), value))
                .collect(),
        }
    }
}

fn url_host(server_url: &str) -> Option<&str> {
    let (_, rest) = server_url.split_once("://")?;
    Some(rest)
}

/// The dialog a git action that failed to authenticate opens.
pub fn on_git_failed(args: &[String], refresh: &Refresh, error: &str) -> Option<SignIn> {
    let failure = authentication_failure(error)?;
    let mut dialog = SignIn::new(
        &failure.server_url,
        failure.username.as_deref(),
        args.to_vec(),
        *refresh,
    );
    dialog.reason = if failure.forbidden {
        Some(Reason::Forbidden)
    } else if error.contains("Authentication failed for '") {
        Some(Reason::Rejected)
    } else {
        None
    };
    Some(dialog)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| arg.to_string()).collect()
    }

    #[test]
    fn ignores_other_failures() {
        let error = "fatal: couldn't find remote ref main";
        assert!(on_git_failed(&args(&["pull"]), &Refresh::All, error).is_none());
    }

    #[test]
    fn asks_when_git_had_no_credential() {
        let error =
            "fatal: could not read Username for 'https://github.com': terminal prompts disabled";
        let dialog =
            on_git_failed(&args(&["push", "origin", "main"]), &Refresh::All, error).unwrap();
        assert_eq!(dialog.server_url, "https://github.com");
        assert_eq!(dialog.username, "");
        assert_eq!(dialog.reason, None);
        assert_eq!(dialog.args, args(&["push", "origin", "main"]));
        assert_eq!(dialog.title(), "Sign in to github.com");
    }

    #[test]
    fn says_the_server_rejected_the_credential() {
        let error = "remote: Invalid username or password.\n\
                     fatal: Authentication failed for 'https://ada@gitlab.com/owner/repo.git/'";
        let dialog = on_git_failed(&args(&["fetch"]), &Refresh::All, error).unwrap();
        assert_eq!(dialog.server_url, "https://gitlab.com");
        assert_eq!(dialog.username, "ada");
        assert_eq!(dialog.reason, Some(Reason::Rejected));
    }

    #[test]
    fn says_the_server_refused_on_403() {
        let error = "fatal: unable to access 'https://github.com/owner/repo.git/': \
                     The requested URL returned error: 403";
        let dialog = on_git_failed(&args(&["push"]), &Refresh::All, error).unwrap();
        assert_eq!(dialog.reason, Some(Reason::Forbidden));
    }

    #[test]
    fn runs_the_action_again_with_the_credential() {
        let mut dialog = SignIn::new(
            "https://github.com",
            Some("ada"),
            args(&["push"]),
            Refresh::LogsAndBranches,
        );
        dialog.password = "token".into();
        let UiAction::GitWithEnv {
            args: retried,
            refresh,
            env,
        } = dialog.retry()
        else {
            panic!("not a git action");
        };
        assert_eq!(retried, args(&["push"]));
        assert_eq!(refresh, Refresh::LogsAndBranches);
        let value = |key: &str| {
            env.iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value.as_str())
        };
        assert_eq!(value("GITGUD_CREDENTIAL_URL"), Some("https://github.com"));
        assert_eq!(value("GITGUD_CREDENTIAL_USERNAME"), Some("ada"));
        assert_eq!(value("GITGUD_CREDENTIAL_PASSWORD"), Some("token"));
    }
}
