//! LLM CLIs: those installed, their consoles running, Claude Code's sessions (running, ended) and subagents.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use serde_json::Value;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use crate::transcript::{self, TranscriptMatch, claude_project_dir_name, modified_ms};

mod claude_files;
mod labels;
mod processes;
mod search;
mod worktrees;

pub use claude_files::*;
pub use labels::*;
pub use processes::*;
pub use search::*;
pub use worktrees::*;

/// LLM CLIs, by the name of their program or script.
pub const LLM_CLIS: &[&str] = &[
    "claude",
    "codex",
    "gemini",
    "qwen",
    "aider",
    "opencode",
    "crush",
    "goose",
    "cursor-agent",
    "copilot",
    "amp",
];

/// Ended Claude sessions listed per worktree, the most recent first.
pub const ENDED_SESSIONS_PER_WORKTREE: usize = 10;

const MINUTE_MS: u64 = 60_000;
const HOUR_MS: u64 = 60 * MINUTE_MS;

/// An LLM console open in a folder; Claude Code also tells its session's name and whether it works.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LlmSession {
    /// `claude`, `codex`, `gemini`…
    pub tool: String,
    pub cwd: String,
    pub pid: Option<u32>,
    /// Claude Code's session id, naming its transcript.
    pub session_id: Option<String>,
    /// The cwd Claude started in, naming its transcripts' folder.
    pub start_cwd: Option<String>,
    pub name: Option<String>,
    pub is_busy: bool,
    /// When its transcript last changed, for a session no longer running.
    pub ended_at_ms: Option<u64>,
    /// A Claude subagent, running inside its parent's process.
    pub subagent: Option<Subagent>,
    /// Its transcript, when not named after its cwd and session id.
    pub transcript_path: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Subagent {
    pub parent_session_id: String,
    pub status: SubagentStatus,
    /// The linked worktree Claude Code made for it, if any.
    pub worktree_path: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubagentStatus {
    Working,
    Done,
    Stopped,
}

/// What a running agent does: Claude tells whether it works or waits for the user; other CLIs just run;
/// a subagent works or ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentStatus {
    Working,
    Waiting,
    Running,
    Done,
    Stopped,
}

/// A running process started as one of the CLIs, with its working directory.
#[derive(Clone, Debug, PartialEq)]
pub struct FoundProcess {
    pub pid: u32,
    pub parent_pid: Option<u32>,
    pub name: String,
    pub cwd: String,
    pub start_time_secs: u64,
}

/// A program GitGud runs in one of its terminals.
#[derive(Clone, Debug, PartialEq)]
pub struct GitgudTerminal {
    pub pid: u32,
    pub program: String,
    pub args: Vec<String>,
    pub cwd: String,
}

/// A Claude session run in GitGud's terminals, resumed when the app starts again.
#[derive(Clone, Debug, PartialEq)]
pub struct GitgudClaudeAgent {
    pub cwd: String,
    pub session_id: String,
}

/// What Claude Code tells of a running session, in `<config dir>/sessions/<pid>.json`.
#[derive(Clone, Debug, PartialEq)]
pub struct ClaudeStatus {
    pub session_id: Option<String>,
    pub start_cwd: Option<String>,
    pub name: Option<String>,
    pub is_busy: bool,
}

/// Claude Code's config dir: its running sessions and the transcripts of each cwd.
#[derive(Clone, Debug, PartialEq)]
pub struct ClaudeConfig {
    pub config_dir: PathBuf,
}

impl ClaudeConfig {
    /// `CLAUDE_CONFIG_DIR`, else `~/.claude`.
    pub fn from_env() -> Option<Self> {
        let config_dir = std::env::var_os("CLAUDE_CONFIG_DIR")
            .map(PathBuf::from)
            .or_else(|| {
                let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
                Some(PathBuf::from(home).join(".claude"))
            })?;
        Some(Self { config_dir })
    }

    pub fn sessions_dir(&self) -> PathBuf {
        self.config_dir.join("sessions")
    }

    /// Where the transcripts of the sessions started in `cwd` go.
    pub fn project_dir(&self, cwd: &str) -> PathBuf {
        self.config_dir
            .join("projects")
            .join(claude_project_dir_name(cwd))
    }

    /// Claude Code's transcript of the session, `None` for other CLIs.
    pub fn transcript_path(&self, session: &LlmSession) -> Option<PathBuf> {
        if let Some(path) = &session.transcript_path {
            return Some(path.clone());
        }
        let session_id = session.session_id.as_ref()?;
        let start_cwd = session.start_cwd.as_deref().unwrap_or(&session.cwd);
        Some(
            self.project_dir(start_cwd)
                .join(format!("{session_id}.jsonl")),
        )
    }
}

#[cfg(test)]
mod tests;
