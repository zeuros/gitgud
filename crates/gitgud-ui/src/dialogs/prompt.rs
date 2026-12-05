//! Asks for one line of text, then runs git with it.

use gitgud_core::repos::Refresh;

use super::form::{Footer, error_label, footer};
use crate::app::ViewContext;

/// The placeholder in `args` the text replaces.
const TEXT_PLACEHOLDER: &str = "{}";

/// `args` holds `{}` where the text goes.
pub struct Prompt {
    pub title: String,
    pub text: String,
    pub args: Vec<String>,
    pub refresh: Refresh,
    is_focus_requested: bool,
}

impl Prompt {
    pub fn new(title: &str, initial_text: &str, args: Vec<String>, refresh: Refresh) -> Self {
        Self {
            title: title.into(),
            text: initial_text.into(),
            args,
            refresh,
            is_focus_requested: false,
        }
    }

    pub fn title(&self) -> String {
        self.title.clone()
    }

    pub fn show(&mut self, ui: &mut egui::Ui, view: &mut ViewContext) -> bool {
        let text_edit =
            ui.add(egui::TextEdit::singleline(&mut self.text).desired_width(f32::INFINITY));
        if !self.is_focus_requested {
            text_edit.request_focus();
            self.is_focus_requested = true;
        }

        let text = self.text.trim();
        let error = (!text.is_empty() && names_a_ref(&self.args))
            .then(|| ref_name_error(text))
            .flatten();
        if let Some(error) = error {
            error_label(ui, error);
        }
        let can_submit = !text.is_empty() && error.is_none();

        let entered =
            text_edit.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
        match footer(ui, "Confirm", can_submit) {
            Footer::Cancel => true,
            Footer::Submit => self.submit(view),
            Footer::None if entered && can_submit => self.submit(view),
            Footer::None => false,
        }
    }

    fn submit(&self, view: &mut ViewContext) -> bool {
        let args = with_text(&self.args, self.text.trim());
        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        view.git(&arg_refs, self.refresh);
        true
    }
}

/// `args` with each `{}` replaced by `text`.
pub fn with_text(args: &[String], text: &str) -> Vec<String> {
    args.iter()
        .map(|arg| arg.replace(TEXT_PLACEHOLDER, text))
        .collect()
}

/// Whether the text names a new branch or tag: not a message (`-m {}`) or another value.
fn names_a_ref(args: &[String]) -> bool {
    let creates_ref = matches!(
        args.first().map(String::as_str),
        Some("branch" | "tag" | "switch" | "checkout" | "worktree")
    );
    let follows_message_flag = args.windows(2).any(|pair| {
        matches!(pair[0].as_str(), "-m" | "--message") && pair[1].contains(TEXT_PLACEHOLDER)
    });
    creates_ref && !follows_message_flag
}

/// Why `name` isn't a valid branch or tag name, after `git check-ref-format`'s rules.
pub fn ref_name_error(name: &str) -> Option<&'static str> {
    const FORBIDDEN_CHARACTERS: &[char] = &[' ', '~', '^', ':', '?', '*', '[', '\\'];
    if name == "@" {
        Some("Can't be \"@\"")
    } else if name.starts_with('-') {
        Some("Can't start with \"-\"")
    } else if name.starts_with('/') || name.ends_with('/') || name.contains("//") {
        Some("Can't start or end with \"/\", or hold \"//\"")
    } else if name.ends_with('.') || name.ends_with(".lock") {
        Some("Can't end with \".\" or \".lock\"")
    } else if name.contains("..") || name.contains("@{") {
        Some("Can't hold \"..\" or \"@{\"")
    } else if name.split('/').any(|component| component.starts_with('.')) {
        Some("A part can't start with \".\"")
    } else if name
        .chars()
        .any(|character| character.is_control() || FORBIDDEN_CHARACTERS.contains(&character))
    {
        Some("Can't hold spaces or ~ ^ : ? * [ \\")
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(|arg| arg.to_string()).collect()
    }

    #[test]
    fn the_text_replaces_the_placeholder() {
        assert_eq!(
            with_text(&strings(&["branch", "-m", "old", "{}"]), "new"),
            ["branch", "-m", "old", "new"]
        );
        assert_eq!(
            with_text(&strings(&["tag", "{}", "abc"]), "v1"),
            ["tag", "v1", "abc"]
        );
    }

    #[test]
    fn only_ref_names_are_checked() {
        assert!(names_a_ref(&strings(&["branch", "{}", "abc"])));
        assert!(names_a_ref(&strings(&["checkout", "-b", "{}"])));
        assert!(!names_a_ref(&strings(&["tag", "-a", "v1", "-m", "{}"])));
        assert!(!names_a_ref(&strings(&["stash", "push", "-m", "{}"])));
    }

    #[test]
    fn valid_ref_names_pass() {
        for name in ["main", "feature/login", "fix-1.2", "v1.0", "a@b"] {
            assert_eq!(ref_name_error(name), None, "{name}");
        }
    }

    #[test]
    fn invalid_ref_names_are_refused() {
        for name in [
            "@", "-x", "/x", "x/", "a//b", "x.", "x.lock", "a..b", "a@{b", ".x", "a/.b", "a b",
            "a~b", "a^b", "a:b", "a?b", "a*b", "a[b", "a\\b", "a\tb",
        ] {
            assert!(ref_name_error(name).is_some(), "{name}");
        }
    }
}
