//! The errors of running git: its non-zero exits, I/O, and output of an unexpected shape.

use std::fmt;

#[derive(Debug)]
pub enum Error {
    /// git ran and exited non-zero.
    Git {
        args: Vec<String>,
        status: Option<i32>,
        stderr: String,
    },
    Io(std::io::Error),
    /// git's output didn't have the expected shape.
    Parse(String),
    /// Another git process kept `index.lock` past the wait.
    Locked(std::path::PathBuf),
}

pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Git { args, stderr, .. } => {
                write!(f, "git {}: {}", shown_args(args), stderr.trim())
            }
            Error::Io(error) => write!(f, "{error}"),
            Error::Parse(message) => write!(f, "unexpected git output: {message}"),
            Error::Locked(_) => write!(
                f,
                "Another git process is running: its index.lock is still there (remove it if no git process is left)"
            ),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Error::Io(error)
    }
}

/// The arguments shown in an error: the first ones, then how many more.
const SHOWN_ARGS_COUNT: usize = 8;

fn shown_args(args: &[String]) -> String {
    let shown = args[..args.len().min(SHOWN_ARGS_COUNT)].join(" ");
    match args.len().saturating_sub(SHOWN_ARGS_COUNT) {
        0 => shown,
        more => format!("{shown} … ({more} more)"),
    }
}

#[cfg(test)]
mod tests;
