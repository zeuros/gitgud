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
mod tests;
