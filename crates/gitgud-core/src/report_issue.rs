//! A new GitHub issue's URL, prefilled with a template, the app's environment and its latest git commands.

use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};

const NEW_ISSUE_URL: &str = "https://github.com/zeuros/gitgud/issues/new";
/// GitHub rejects longer new-issue URLs.
pub const MAX_ISSUE_URL_LENGTH: usize = 8000;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Environment {
    pub app_version: String,
    pub package_format: Option<String>,
    pub os: String,
    pub arch: String,
}

fn issue_body(environment: &Environment, git_commands: &[String]) -> String {
    let mut lines = vec![
        "### What happened".to_string(),
        String::new(),
        String::new(),
        "### Steps to reproduce".into(),
        String::new(),
        "1. ".into(),
        String::new(),
        "### Expected behavior".into(),
        String::new(),
        String::new(),
        "### Environment".into(),
        String::new(),
        format!("- GitGud: {}", environment.app_version),
        format!("- OS: {} {}", environment.os, environment.arch),
    ];
    if let Some(package_format) = &environment.package_format {
        lines.push(format!("- Package: {package_format}"));
    }
    if !git_commands.is_empty() {
        lines.extend(["", "### Recent git commands", "", "```text"].map(String::from));
        lines.extend(git_commands.iter().cloned());
        lines.push("```".into());
    }
    lines.join("\n")
}

fn issue_url(environment: &Environment, git_commands: &[String]) -> String {
    let body = issue_body(environment, git_commands);
    format!(
        "{NEW_ISSUE_URL}?body={}",
        utf8_percent_encode(&body, NON_ALPHANUMERIC)
    )
}

/// `git_commands` oldest first; the oldest are left out until the URL fits.
pub fn report_issue_url(environment: &Environment, git_commands: &[String]) -> String {
    (0..=git_commands.len())
        .map(|first| issue_url(environment, &git_commands[first..]))
        .find(|url| url.len() <= MAX_ISSUE_URL_LENGTH)
        .unwrap_or_else(|| issue_url(environment, &[]))
}

#[cfg(test)]
mod tests;
