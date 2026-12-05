//! Asks for a username and password when git fails to authenticate, then runs the command again.

use crate::app::ViewContext;
use gitgud_core::repos::Refresh;
pub struct SignIn {
    pub server_url: String,
    pub username: String,
    /// The git action to run again with the credential.
    pub args: Vec<String>,
    pub refresh: Refresh,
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
        }
    }

    pub fn title(&self) -> String {
        format!("Sign in to {}", self.server_url)
    }

    pub fn show(&mut self, _ui: &mut egui::Ui, _view: &mut ViewContext) -> bool {
        false
    }
}

/// The dialog a git action that failed to authenticate opens.
pub fn on_git_failed(_args: &[String], _refresh: &Refresh, _error: &str) -> Option<SignIn> {
    None
}
