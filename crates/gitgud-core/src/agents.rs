//! LLM CLIs: those installed, their consoles running, Claude Code's sessions (running, ended) and subagents.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use jiff::tz::TimeZone;
use jiff::{Timestamp, ZonedDateTime};
use serde_json::Value;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

use crate::transcript::{self, TranscriptMatch, claude_project_dir_name, modified_ms};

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

/// The `names` found on PATH, in the given order.
pub fn find_programs(names: &[&str]) -> Vec<String> {
    names
        .iter()
        .filter(|name| find_on_path(name).is_some())
        .map(|name| name.to_string())
        .collect()
}

fn find_on_path(name: &str) -> Option<PathBuf> {
    let extensions: Vec<String> = if cfg!(windows) {
        std::env::var("PATHEXT")
            .unwrap_or_else(|_| ".EXE;.CMD;.BAT".into())
            .split(';')
            .map(str::to_lowercase)
            .collect()
    } else {
        vec![String::new()]
    };
    std::env::split_paths(&std::env::var_os("PATH")?)
        .flat_map(|dir| {
            extensions
                .iter()
                .map(move |extension| dir.join(format!("{name}{extension}")))
        })
        .find(|path| path.is_file())
}

/// Running processes started as one of `names` (the program itself, or the script an interpreter runs, as in
/// `node …/bin/gemini`). Other users' processes, whose directory can't be read, are left out.
pub fn find_processes(names: &[&str]) -> Vec<FoundProcess> {
    let Ok(mut system) = System::new() else {
        return Vec::new();
    };
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing()
            .with_cmd(UpdateKind::Always)
            .with_cwd(UpdateKind::Always)
            .without_tasks(),
    );
    system
        .processes()
        .values()
        .filter_map(|process| {
            let name = process
                .cmd()
                .iter()
                .take(2)
                .filter_map(|arg| Path::new(arg).file_stem()?.to_str())
                .find(|program| names.contains(program))?
                .to_string();
            Some(FoundProcess {
                pid: process.pid().as_u32(),
                parent_pid: process.parent().map(|pid| pid.as_u32()),
                name,
                cwd: process.cwd()?.to_str()?.to_string(),
                start_time_secs: process.start_time(),
            })
        })
        .collect()
}

/// A CLI often runs as a launcher and its child (node wrapper + native binary): only the launcher is a console.
/// The oldest started first, so the order stays as consoles come and go.
pub fn llm_consoles(processes: &[FoundProcess]) -> Vec<FoundProcess> {
    let mut consoles: Vec<FoundProcess> = processes
        .iter()
        .filter(|process| {
            !processes
                .iter()
                .any(|parent| Some(parent.pid) == process.parent_pid && parent.name == process.name)
        })
        .cloned()
        .collect();
    consoles.sort_by_key(|console| (console.start_time_secs, console.pid));
    consoles
}

fn string_field(json: &Value, key: &str) -> Option<String> {
    json[key].as_str().map(String::from)
}

fn parse_object(json: &str) -> Option<Value> {
    serde_json::from_str::<Value>(json)
        .ok()
        .filter(Value::is_object)
}

/// Reads Claude Code's `sessions/<pid>.json`: its name, and `busy` while it works.
pub fn parse_claude_status(json: &str) -> Option<ClaudeStatus> {
    let status = parse_object(json)?;
    Some(ClaudeStatus {
        session_id: string_field(&status, "sessionId"),
        start_cwd: string_field(&status, "cwd"),
        name: string_field(&status, "name"),
        is_busy: status["status"] == "busy",
    })
}

/// A subagent of the running Claude session `parent`, from the meta.json Claude Code writes next to its transcript.
/// Its cwd is its worktree, if it has one.
pub fn parse_subagent(
    json: &str,
    parent: &LlmSession,
    agent_id: &str,
    transcript_path: PathBuf,
) -> Option<LlmSession> {
    let parent_session_id = parent.session_id.as_ref()?;
    let meta = parse_object(json)?;
    let worktree_path = string_field(&meta, "worktreePath");
    let status = if meta["stoppedByUser"] == true {
        SubagentStatus::Stopped
    } else if meta["finished"] == true {
        SubagentStatus::Done
    } else {
        SubagentStatus::Working
    };
    Some(LlmSession {
        tool: "claude".into(),
        cwd: worktree_path.clone().unwrap_or_else(|| parent.cwd.clone()),
        session_id: Some(format!("{parent_session_id}/{agent_id}")),
        name: string_field(&meta, "description"),
        is_busy: status == SubagentStatus::Working,
        subagent: Some(Subagent {
            parent_session_id: parent_session_id.clone(),
            status,
            worktree_path,
        }),
        transcript_path: Some(transcript_path),
        ..LlmSession::default()
    })
}

/// "claude: fix-it (working)", "claude: fix-it (waiting for you)", "codex", "claude: 2026-11-24 18:02 (ended)",
/// "subagent: Fix parser (done)".
pub fn session_label(session: &LlmSession, time_zone: &TimeZone) -> String {
    let LlmSession {
        tool,
        name,
        is_busy,
        ended_at_ms,
        subagent,
        ..
    } = session;
    if let Some(subagent) = subagent {
        let status = match subagent.status {
            SubagentStatus::Working => "working",
            SubagentStatus::Done => "done",
            SubagentStatus::Stopped => "stopped",
        };
        return format!("subagent: {} ({status})", name.as_ref().unwrap_or(tool));
    }
    if let Some(ended_at_ms) = ended_at_ms {
        let name = name
            .clone()
            .unwrap_or_else(|| format_ms(*ended_at_ms, time_zone, "%Y-%m-%d %H:%M"));
        return format!("{tool}: {name} (ended)");
    }
    match name {
        None => tool.clone(),
        Some(name) => {
            let status = if *is_busy {
                "working"
            } else {
                "waiting for you"
            };
            format!("{tool}: {name} ({status})")
        }
    }
}

fn zoned(time_ms: u64, time_zone: &TimeZone) -> ZonedDateTime {
    Timestamp::from_millisecond(time_ms as i64)
        .unwrap_or_default()
        .to_zoned_datetime(time_zone.clone())
}

fn format_ms(time_ms: u64, time_zone: &TimeZone, format: &str) -> String {
    zoned(time_ms, time_zone).strftime(format).to_string()
}

pub fn agent_status(session: &LlmSession) -> AgentStatus {
    match &session.subagent {
        Some(subagent) => match subagent.status {
            SubagentStatus::Working => AgentStatus::Working,
            SubagentStatus::Done => AgentStatus::Done,
            SubagentStatus::Stopped => AgentStatus::Stopped,
        },
        None if session.tool != "claude" => AgentStatus::Running,
        None if session.is_busy => AgentStatus::Working,
        None => AgentStatus::Waiting,
    }
}

/// The agent's name: Claude's title of its transcript, else the session's name, else its CLI.
pub fn agent_name<'a>(session: &'a LlmSession, title: Option<&'a str>) -> &'a str {
    title.or(session.name.as_deref()).unwrap_or(&session.tool)
}

/// "just now", "5 min ago", "3 h ago", "yesterday", "4 days ago", then the date.
pub fn relative_time(time_ms: u64, now: &ZonedDateTime) -> String {
    let now_ms = now.timestamp().as_millisecond().max(0) as u64;
    let elapsed_ms = now_ms.saturating_sub(time_ms);
    if elapsed_ms < MINUTE_MS {
        return "just now".into();
    }
    if elapsed_ms < HOUR_MS {
        return format!("{} min ago", elapsed_ms / MINUTE_MS);
    }

    let time = zoned(time_ms, now.time_zone());
    let days = now
        .date()
        .since(time.date())
        .map_or(0, |span| span.get_days());
    match days {
        0 => format!("{} h ago", elapsed_ms / HOUR_MS),
        1 => "yesterday".into(),
        2..7 => format!("{days} days ago"),
        _ => time.strftime("%Y-%m-%d").to_string(),
    }
}

/// The same session in two snapshots: its process while it runs, its Claude session after.
pub fn is_same_session(a: &LlmSession, b: &LlmSession) -> bool {
    match a.pid {
        Some(pid) => b.pid == Some(pid),
        None => a.session_id.is_some() && a.session_id == b.session_id,
    }
}

/// The opened session as last seen: running, else ended since `last_seen`, else as opened.
pub fn opened_session_now(
    opened: &LlmSession,
    running: &[LlmSession],
    last_seen: Option<&LlmSession>,
    now_ms: u64,
) -> LlmSession {
    if let Some(now) = running
        .iter()
        .find(|session| is_same_session(opened, session))
    {
        return now.clone();
    }
    match last_seen.filter(|last_seen| is_same_session(opened, last_seen)) {
        Some(last_seen) => LlmSession {
            is_busy: false,
            ended_at_ms: Some(last_seen.ended_at_ms.unwrap_or(now_ms)),
            ..last_seen.clone()
        },
        None => opened.clone(),
    }
}

/// The CLI a new agent starts with: the last one started, else Claude, else the first installed.
pub fn selected_cli<'a>(last_started: Option<&'a str>, installed: &'a [String]) -> Option<&'a str> {
    [last_started, Some("claude")]
        .into_iter()
        .flatten()
        .find(|cli| installed.iter().any(|installed| installed == cli))
        .or(installed.first().map(String::as_str))
}

/// The Claude sessions run in GitGud's terminals, to resume when the app starts again.
pub fn gitgud_claude_agents(
    terminals: &[GitgudTerminal],
    sessions: &[LlmSession],
) -> Vec<GitgudClaudeAgent> {
    terminals
        .iter()
        .filter(|terminal| terminal.program == "claude")
        .filter_map(|terminal| {
            let resumed_session_id = match terminal.args.as_slice() {
                [flag, session_id, ..] if flag == "--resume" => Some(session_id.clone()),
                _ => None,
            };
            let session_id = sessions
                .iter()
                .find(|session| session.pid == Some(terminal.pid))
                .and_then(|session| session.session_id.clone())
                .or(resumed_session_id)?;
            Some(GitgudClaudeAgent {
                cwd: terminal.cwd.clone(),
                session_id,
            })
        })
        .collect()
}

fn is_inside(path: &str, dir: &str) -> bool {
    path.strip_prefix(dir)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '\\']))
}

/// The worktree holding `path`: the innermost one, as linked worktrees often live inside the main worktree
/// (`.claude/worktrees/…`).
pub fn worktree_holding<'a>(path: &str, worktree_paths: &[&'a str]) -> Option<&'a str> {
    worktree_paths
        .iter()
        .filter(|worktree_path| is_inside(path, worktree_path))
        .max_by_key(|worktree_path| worktree_path.len())
        .copied()
}

/// The sessions open in each worktree, by worktree path.
pub fn sessions_by_worktree<'a>(
    sessions: &'a [LlmSession],
    worktree_paths: &[&'a str],
) -> HashMap<&'a str, Vec<&'a LlmSession>> {
    let mut by_worktree: HashMap<&str, Vec<&LlmSession>> = HashMap::new();
    for session in sessions {
        if let Some(worktree_path) = worktree_holding(&session.cwd, worktree_paths) {
            by_worktree.entry(worktree_path).or_default().push(session);
        }
    }
    by_worktree
}

/// The LLM consoles running, the oldest started first; Claude's tell their session.
pub fn read_sessions(claude: &ClaudeConfig) -> Vec<LlmSession> {
    llm_consoles(&find_processes(LLM_CLIS))
        .into_iter()
        .map(|FoundProcess { pid, name, cwd, .. }| {
            let session = LlmSession {
                pid: Some(pid),
                cwd,
                ..LlmSession::default()
            };
            let status = (name == "claude")
                .then(|| read_claude_status(claude, pid))
                .flatten();
            let session = match status {
                Some(status) => LlmSession {
                    session_id: status.session_id,
                    start_cwd: status.start_cwd,
                    name: status.name,
                    is_busy: status.is_busy,
                    ..session
                },
                None => session,
            };
            LlmSession {
                tool: name,
                ..session
            }
        })
        .collect()
}

fn read_claude_status(claude: &ClaudeConfig, pid: u32) -> Option<ClaudeStatus> {
    let json = std::fs::read_to_string(claude.sessions_dir().join(format!("{pid}.json"))).ok()?;
    parse_claude_status(&json)
}

/// The running Claude sessions' subagents: those working, and those done in a worktree, until it's removed.
/// Claude Code writes them next to the parent's transcript: `subagents/agent-<id>.jsonl`, and its `.meta.json`.
pub fn read_subagents(
    claude: &ClaudeConfig,
    running: &[LlmSession],
    worktree_paths: &[&str],
) -> Vec<LlmSession> {
    running
        .iter()
        .filter(|session| session.tool == "claude")
        .filter_map(|parent| {
            let session_id = parent.session_id.as_ref()?;
            let start_cwd = parent.start_cwd.as_deref().unwrap_or(&parent.cwd);
            Some((
                parent,
                claude
                    .project_dir(start_cwd)
                    .join(session_id)
                    .join("subagents"),
            ))
        })
        .flat_map(|(parent, dir)| {
            files_ending_with(&dir, ".meta.json")
                .into_iter()
                .filter_map(move |(agent_id, meta_path)| {
                    let json = std::fs::read_to_string(meta_path).ok()?;
                    let transcript_path = dir.join(format!("{agent_id}.jsonl"));
                    parse_subagent(&json, parent, &agent_id, transcript_path)
                })
        })
        .filter(|session| {
            let Some(subagent) = &session.subagent else {
                return false;
            };
            subagent.status == SubagentStatus::Working
                || subagent
                    .worktree_path
                    .as_deref()
                    .is_some_and(|path| worktree_paths.contains(&path))
        })
        .collect()
}

/// The files of `dir` whose name ends with `suffix`: the name without it, and the path.
fn files_ending_with(dir: &Path, suffix: &str) -> Vec<(String, PathBuf)> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let file_name = entry.file_name().into_string().ok()?;
            let stem = file_name.strip_suffix(suffix)?.to_string();
            Some((stem, entry.path()))
        })
        .collect()
}

/// The Claude sessions that ran in each worktree and ended, by worktree path, the most recent first.
pub fn read_ended_sessions(
    claude: &ClaudeConfig,
    worktree_paths: &[&str],
    running: &[LlmSession],
) -> HashMap<String, Vec<LlmSession>> {
    let running_session_ids: HashSet<&str> = running
        .iter()
        .filter_map(|session| session.session_id.as_deref())
        .collect();
    worktree_paths
        .iter()
        .map(|worktree_path| {
            let mut sessions: Vec<LlmSession> =
                files_ending_with(&claude.project_dir(worktree_path), ".jsonl")
                    .into_iter()
                    .filter(|(session_id, _)| !running_session_ids.contains(session_id.as_str()))
                    .map(|(session_id, path)| LlmSession {
                        tool: "claude".into(),
                        cwd: worktree_path.to_string(),
                        session_id: Some(session_id),
                        ended_at_ms: Some(modified_ms(&path).unwrap_or(0)),
                        ..LlmSession::default()
                    })
                    .collect();
            sessions.sort_by_key(|session| std::cmp::Reverse(session.ended_at_ms));
            sessions.truncate(ENDED_SESSIONS_PER_WORKTREE);
            (worktree_path.to_string(), sessions)
        })
        .collect()
}

/// Claude's title of each session, by session id; read again when its transcript changes.
#[derive(Clone, Debug, Default)]
pub struct SessionTitles {
    pub titles_by_session_id: HashMap<String, String>,
    /// The transcripts' modification time when their title was read.
    read_mtimes_by_path: HashMap<PathBuf, u64>,
}

impl SessionTitles {
    /// Reads the titles of the sessions whose transcript changed since last read.
    pub fn refresh(&mut self, claude: &ClaudeConfig, sessions: &[LlmSession]) {
        let changed: Vec<(String, PathBuf, u64)> = sessions
            .iter()
            .filter_map(|session| {
                let path = claude.transcript_path(session)?;
                let session_id = session.session_id.clone()?;
                let mtime_ms = session
                    .ended_at_ms
                    .or_else(|| modified_ms(&path))
                    .unwrap_or(0);
                (self.read_mtimes_by_path.get(&path) != Some(&mtime_ms))
                    .then_some((session_id, path, mtime_ms))
            })
            .collect();
        if changed.is_empty() {
            return;
        }

        let paths: Vec<PathBuf> = changed.iter().map(|(_, path, _)| path.clone()).collect();
        let titles = transcript::titles(&paths);
        for ((session_id, path, mtime_ms), title) in changed.into_iter().zip(titles) {
            self.read_mtimes_by_path.insert(path, mtime_ms);
            if let Some(title) = title {
                self.titles_by_session_id.insert(session_id, title);
            }
        }
    }

    /// Claude's title of the session, if it has one yet.
    pub fn title_of(&self, session: &LlmSession) -> Option<&str> {
        self.titles_by_session_id
            .get(session.session_id.as_ref()?)
            .map(String::as_str)
    }
}

/// A transcript holding the words searched, as a session of a worktree.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionMatch {
    pub session: LlmSession,
    pub worktree_path: String,
    pub found: TranscriptMatch,
}

/// The Claude sessions of the worktrees whose prompts or answers hold `query`, the most recent first, each sent to
/// `on_match` as found (see `transcript::search`). Returns the number sent.
pub fn search_sessions(
    claude: &ClaudeConfig,
    worktree_paths: &[&str],
    running: &[LlmSession],
    query: &str,
    keep_going: &(dyn Fn() -> bool + Sync),
    on_match: &(dyn Fn(SessionMatch) -> bool + Sync),
) -> usize {
    let worktree_path_of_dir: HashMap<PathBuf, &str> = worktree_paths
        .iter()
        .map(|worktree_path| (claude.project_dir(worktree_path), *worktree_path))
        .collect();
    let dirs: Vec<PathBuf> = worktree_path_of_dir.keys().cloned().collect();
    transcript::search(&dirs, query, keep_going, &|found| {
        let worktree_path = found
            .path
            .parent()
            .and_then(|dir| worktree_path_of_dir.get(dir))
            .copied()
            .unwrap_or_default();
        let session_id = found
            .path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let session = running
            .iter()
            .find(|session| session.session_id.as_deref() == Some(session_id.as_str()))
            .cloned()
            .unwrap_or_else(|| LlmSession {
                tool: "claude".into(),
                cwd: worktree_path.to_string(),
                session_id: Some(session_id),
                ended_at_ms: Some(found.modified_ms),
                ..LlmSession::default()
            });
        on_match(SessionMatch {
            session,
            worktree_path: worktree_path.to_string(),
            found,
        })
    })
}

#[cfg(test)]
mod tests;
