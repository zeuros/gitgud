//! Undo and redo, derived from the HEAD reflog alone: they survive restarts and follow actions done outside the app.
//!
//! Our own moves are tagged through `GIT_REFLOG_ACTION` ("gitgud undo: <original subject>"), so the reflog reads
//! back as an editor-like history: an undo cancels the action below it, a redo cancels an undo.
//!
//! Actions that don't move HEAD (stashes, branches, tags) leave no trace there, so they are journaled as entries
//! keeping HEAD in place ("gitgud did: <json>"), holding what it takes to revert them.

use std::collections::HashMap;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::git::NOOP_EDITOR;
use crate::{Error, Git, Result};

mod journal;
mod plan;
mod reflog;
mod run;

pub use journal::*;
pub use plan::*;
pub use reflog::*;
pub use run::*;

#[derive(Clone, Debug, PartialEq)]
pub struct ReflogEntry {
    pub sha: String,
    pub subject: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UndoKind {
    Checkout,
    Commit,
    Reset,
    Merge,
    Pull,
    CherryPick,
    Revert,
    Rebase,
    RebaseInProgress,
    Journal,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Marker {
    Undo,
    Redo,
}

impl Marker {
    fn word(self) -> &'static str {
        match self {
            Marker::Undo => "undo",
            Marker::Redo => "redo",
        }
    }
}

/// An action that left no trace on HEAD, as journaled in the reflog. Its JSON is the 2.x app's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "kebab-case")]
pub enum JournalPayload {
    Stash {
        sha: String,
        #[serde(rename = "msg")]
        message: String,
    },
    StashPop {
        sha: String,
        #[serde(rename = "msg")]
        message: String,
    },
    StashDrop {
        sha: String,
        #[serde(rename = "msg")]
        message: String,
    },
    StashApply {
        sha: String,
    },
    BranchCreate {
        name: String,
        sha: String,
    },
    BranchDelete {
        name: String,
        sha: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        upstream: Option<String>,
    },
    BranchRename {
        from: String,
        to: String,
    },
    BranchMove {
        name: String,
        from: String,
        to: String,
    },
    TagDelete {
        name: String,
        sha: String,
    },
    /// `refname` is the full name on the remote: refs/heads/… or refs/tags/….
    RemoteDelete {
        remote: String,
        #[serde(rename = "ref")]
        refname: String,
        sha: String,
    },
}

/// A user-level action read from the reflog (a whole rebase is one).
#[derive(Clone, Debug, PartialEq)]
pub struct ReflogAction {
    pub kind: UndoKind,
    pub marker: Option<Marker>,
    /// Reflog subject of the user action this is about (the undone / redone one for our own entries).
    pub subject: String,
    pub sha: String,
    /// HEAD before the action, `None` for the oldest entry of the reflog.
    pub previous_sha: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UndoStep {
    pub args: Vec<String>,
    /// Git command whose output is fed to `args` on stdin; nothing runs when it outputs nothing.
    pub input_from: Option<Vec<String>>,
    /// Failing is fine.
    pub optional: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UndoPlan {
    pub label: String,
    pub steps: Vec<UndoStep>,
    /// Run when `steps` fail.
    pub fallback_steps: Option<Vec<UndoStep>>,
    pub marker: Marker,
    /// For steps moving HEAD: the GIT_REFLOG_ACTION making git log them as this undo / redo.
    pub reflog_action: Option<String>,
    /// For a journaled action: what to log once the steps are done.
    pub journal: Option<JournalPayload>,
}

/// What `JournalRecorder` read, by key; a command that failed or printed nothing is missing.
pub type Captured = HashMap<&'static str, String>;

/// What to read before and after a git command to be able to revert it later.
pub struct JournalRecorder {
    pub before: Vec<(&'static str, Vec<String>)>,
    pub after: Vec<(&'static str, Vec<String>)>,
    /// `None` when the command turned out to change nothing worth undoing.
    #[allow(clippy::type_complexity)]
    pub payload: Box<dyn Fn(&Captured, &Captured) -> Option<JournalPayload>>,
}

pub const REFLOG_FORMAT: &str = "%H\t%gs";
/// Enough to walk past long undo / redo chains and rebases of many commits.
pub const REFLOG_DEPTH: usize = 500;

const JOURNAL: &str = "did: ";

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("valid regex")
}

static MARKER: LazyLock<Regex> = LazyLock::new(|| regex(r"^gitgud (undo|redo): "));
static CHECKOUT: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^checkout: moving from (\S+) to (\S+)$"));
static REBASE_END: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^[^:]*rebase[^:]*\((finish|abort)\):"));
static REBASE_START: LazyLock<Regex> = LazyLock::new(|| regex(r"^[^:]*rebase[^:]*\(start\):"));
static REBASE_STEP: LazyLock<Regex> = LazyLock::new(|| regex(r"^[^:]*rebase[^:]*\(\w+\):"));
static RESET_SUFFIX: LazyLock<Regex> = LazyLock::new(|| regex(r": (moving to \S+|updating HEAD)$"));

#[cfg(test)]
mod tests;
