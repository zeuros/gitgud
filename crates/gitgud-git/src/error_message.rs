//! What to tell the user about an error.

use crate::Error;

/// The message to show for an error: git's own words when git failed.
pub fn error_message(error: &Error) -> String {
    match error {
        Error::Git {
            args,
            status,
            stderr,
        } => {
            let stderr = strip_exit_status(stderr);
            if !stderr.is_empty() {
                return stderr.to_string();
            }
            match status {
                Some(code) => format!("git {} exited {code}", args.join(" ")),
                None => format!("git {} was killed", args.join(" ")),
            }
        }
        other => other.to_string(),
    }
}

/// Text without the `exited N` line a shell error starts with, trimmed.
pub fn strip_exit_status(text: &str) -> &str {
    let without_status = text
        .strip_prefix("exited ")
        .and_then(|rest| rest.split_once('\n'))
        .filter(|(code, _)| !code.is_empty() && code.bytes().all(|byte| byte.is_ascii_digit()))
        .map_or(text, |(_, message)| message);
    without_status.trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn git_error(stderr: &str) -> Error {
        Error::Git {
            args: vec!["status".into()],
            status: Some(128),
            stderr: stderr.into(),
        }
    }

    #[test]
    fn reads_an_io_error() {
        let error = Error::Io(std::io::Error::other("boom"));
        assert_eq!(error_message(&error), "boom");
    }

    #[test]
    fn strips_the_exit_status_of_a_git_error() {
        assert_eq!(
            strip_exit_status("exited 128\nfatal: not a git repository\n"),
            "fatal: not a git repository"
        );
        assert_eq!(
            error_message(&git_error("exited 128\nfatal: not a git repository\n")),
            "fatal: not a git repository"
        );
        assert_eq!(
            error_message(&git_error("fatal: not a git repository\n")),
            "fatal: not a git repository"
        );
    }

    #[test]
    fn keeps_text_that_does_not_start_with_an_exit_status() {
        assert_eq!(
            strip_exit_status("exited early\nmore"),
            "exited early\nmore"
        );
    }

    #[test]
    fn names_the_command_when_git_said_nothing() {
        assert_eq!(error_message(&git_error("")), "git status exited 128");
    }
}
