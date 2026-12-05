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
mod tests {
    use super::*;
    use std::fs;

    fn process(pid: u32, parent_pid: u32, name: &str, start_time_secs: u64) -> FoundProcess {
        FoundProcess {
            pid,
            parent_pid: Some(parent_pid),
            name: name.into(),
            cwd: "/repo".into(),
            start_time_secs,
        }
    }

    fn session(tool: &str, cwd: &str) -> LlmSession {
        LlmSession {
            tool: tool.into(),
            cwd: cwd.into(),
            ..LlmSession::default()
        }
    }

    fn named(tool: &str, name: &str, is_busy: bool) -> LlmSession {
        LlmSession {
            name: Some(name.into()),
            is_busy,
            ..session(tool, "/repo")
        }
    }

    fn with_subagent(status: SubagentStatus) -> LlmSession {
        LlmSession {
            subagent: Some(Subagent {
                parent_session_id: "p".into(),
                status,
                worktree_path: None,
            }),
            ..named("claude", "Fix parser", false)
        }
    }

    fn pids(consoles: &[FoundProcess]) -> Vec<u32> {
        consoles.iter().map(|console| console.pid).collect()
    }

    #[test]
    fn consoles_keep_a_launcher_not_its_child_of_the_same_cli() {
        let consoles = llm_consoles(&[
            process(10, 1, "codex", 0),
            process(11, 10, "codex", 0),
            process(20, 2, "claude", 0),
            process(30, 3, "claude", 0),
        ]);
        assert_eq!(pids(&consoles), [10, 20, 30]);
    }

    #[test]
    fn consoles_list_the_oldest_started_first_then_by_pid() {
        let consoles = llm_consoles(&[
            process(30, 1, "codex", 200),
            process(20, 1, "claude", 100),
            process(10, 1, "claude", 200),
        ]);
        assert_eq!(pids(&consoles), [20, 10, 30]);
    }

    #[test]
    fn claude_status_reads_the_session_id_the_name_and_whether_it_works() {
        assert_eq!(
            parse_claude_status(
                r#"{"pid":12,"sessionId":"abc","cwd":"/repo","name":"fix-it","status":"busy"}"#
            ),
            Some(ClaudeStatus {
                session_id: Some("abc".into()),
                start_cwd: Some("/repo".into()),
                name: Some("fix-it".into()),
                is_busy: true,
            })
        );
        assert_eq!(
            parse_claude_status(r#"{"status":"idle"}"#),
            Some(ClaudeStatus {
                session_id: None,
                start_cwd: None,
                name: None,
                is_busy: false,
            })
        );
    }

    #[test]
    fn claude_status_is_none_for_a_broken_file() {
        assert_eq!(parse_claude_status(r#"{"pid":1"#), None);
    }

    #[test]
    fn label_names_a_subagent_by_its_task_and_status() {
        assert_eq!(
            session_label(&with_subagent(SubagentStatus::Done), &TimeZone::UTC),
            "subagent: Fix parser (done)"
        );
    }

    #[test]
    fn label_names_a_session_and_says_whether_it_works() {
        let utc = TimeZone::UTC;
        assert_eq!(
            session_label(&named("claude", "fix-it", true), &utc),
            "claude: fix-it (working)"
        );
        assert_eq!(
            session_label(&named("claude", "fix-it", false), &utc),
            "claude: fix-it (waiting for you)"
        );
    }

    #[test]
    fn label_is_the_tool_for_a_console_without_a_session_name() {
        assert_eq!(
            session_label(&session("codex", "/repo"), &TimeZone::UTC),
            "codex"
        );
    }

    #[test]
    fn label_says_an_ended_session_ended() {
        let ended = LlmSession {
            ended_at_ms: Some(0),
            ..named("claude", "fix-it", false)
        };
        assert_eq!(
            session_label(&ended, &TimeZone::UTC),
            "claude: fix-it (ended)"
        );
        let unnamed = LlmSession {
            ended_at_ms: Some(0),
            ..session("claude", "/repo")
        };
        assert_eq!(
            session_label(&unnamed, &TimeZone::UTC),
            "claude: 1970-01-01 00:00 (ended)"
        );
    }

    #[test]
    fn sessions_go_in_the_innermost_worktree_holding_their_cwd() {
        let worktrees = [
            "/repo",
            "/repo/.claude/worktrees/feature",
            "/elsewhere/hotfix",
        ];
        let sessions = [
            session("claude", "/repo/.claude/worktrees/feature"),
            session("codex", "/repo/src"),
            session("gemini", "/elsewhere/hotfix"),
        ];
        let by_worktree = sessions_by_worktree(&sessions, &worktrees);
        let tools = |worktree_path: &str| -> Vec<&str> {
            by_worktree[worktree_path]
                .iter()
                .map(|session| session.tool.as_str())
                .collect()
        };
        assert_eq!(by_worktree.len(), 3);
        assert_eq!(tools("/repo/.claude/worktrees/feature"), ["claude"]);
        assert_eq!(tools("/repo"), ["codex"]);
        assert_eq!(tools("/elsewhere/hotfix"), ["gemini"]);
    }

    #[test]
    fn sessions_outside_the_worktrees_are_skipped() {
        let sessions = [session("claude", "/repository")];
        assert!(sessions_by_worktree(&sessions, &["/repo"]).is_empty());
    }

    #[test]
    fn gitgud_claude_agents_keep_the_running_session_else_the_one_resumed() {
        let terminal = |pid: u32, program: &str, args: &[&str], cwd: &str| GitgudTerminal {
            pid,
            program: program.into(),
            args: args.iter().map(|arg| arg.to_string()).collect(),
            cwd: cwd.into(),
        };
        let terminals = [
            terminal(1, "claude", &[], "/a"),
            terminal(2, "claude", &["--resume", "old"], "/b"),
            terminal(3, "claude", &[], "/c"),
            terminal(4, "codex", &[], "/d"),
        ];
        let sessions = [
            LlmSession {
                pid: Some(1),
                session_id: Some("s1".into()),
                ..session("claude", "/a")
            },
            LlmSession {
                pid: Some(4),
                ..session("codex", "/d")
            },
        ];
        let agent = |cwd: &str, session_id: &str| GitgudClaudeAgent {
            cwd: cwd.into(),
            session_id: session_id.into(),
        };
        assert_eq!(
            gitgud_claude_agents(&terminals, &sessions),
            [agent("/a", "s1"), agent("/b", "old")]
        );
    }

    #[test]
    fn status_tells_whether_claude_works_or_waits_other_clis_run() {
        assert_eq!(
            agent_status(&named("claude", "x", true)),
            AgentStatus::Working
        );
        assert_eq!(
            agent_status(&named("claude", "x", false)),
            AgentStatus::Waiting
        );
        assert_eq!(agent_status(&session("codex", "/")), AgentStatus::Running);
    }

    #[test]
    fn status_of_a_subagent_is_its_own() {
        assert_eq!(
            agent_status(&with_subagent(SubagentStatus::Done)),
            AgentStatus::Done
        );
    }

    fn parent() -> LlmSession {
        LlmSession {
            start_cwd: Some("/repo".into()),
            pid: Some(10),
            session_id: Some("p1".into()),
            is_busy: true,
            ..session("claude", "/repo/src")
        }
    }

    fn parse(meta: Value) -> Option<LlmSession> {
        parse_subagent(&meta.to_string(), &parent(), "a1", "/t/a1.jsonl".into())
    }

    #[test]
    fn subagent_works_in_its_worktree_until_finished() {
        let worktree_path = "/repo/.claude/worktrees/agent-a1";
        assert_eq!(
            parse(serde_json::json!({"description": "Fix parser", "worktreePath": worktree_path})),
            Some(LlmSession {
                tool: "claude".into(),
                cwd: worktree_path.into(),
                session_id: Some("p1/a1".into()),
                name: Some("Fix parser".into()),
                is_busy: true,
                subagent: Some(Subagent {
                    parent_session_id: "p1".into(),
                    status: SubagentStatus::Working,
                    worktree_path: Some(worktree_path.into()),
                }),
                transcript_path: Some("/t/a1.jsonl".into()),
                ..LlmSession::default()
            })
        );
    }

    #[test]
    fn subagent_without_a_worktree_works_in_its_parents_cwd() {
        assert_eq!(
            parse(serde_json::json!({"description": "Explore"}))
                .unwrap()
                .cwd,
            "/repo/src"
        );
    }

    #[test]
    fn subagent_is_done_once_finished_stopped_when_the_user_stopped_it() {
        let status = |meta| parse(meta).unwrap().subagent.unwrap().status;
        assert_eq!(
            status(serde_json::json!({"finished": true})),
            SubagentStatus::Done
        );
        assert_eq!(
            status(serde_json::json!({"stoppedByUser": true})),
            SubagentStatus::Stopped
        );
    }

    #[test]
    fn subagent_with_an_unreadable_meta_is_skipped() {
        assert_eq!(parse_subagent("{", &parent(), "a1", "/t".into()), None);
    }

    #[test]
    fn name_prefers_claudes_title_then_the_sessions_name_then_the_cli() {
        let claude = named("claude", "gitgud-38", false);
        assert_eq!(agent_name(&claude, Some("Fix login")), "Fix login");
        assert_eq!(agent_name(&claude, None), "gitgud-38");
        assert_eq!(agent_name(&session("codex", "/"), None), "codex");
    }

    #[test]
    fn relative_time_counts_minutes_hours_today_then_days() {
        let at = |day: i8, hour: i8, minute: i8| {
            jiff::civil::date(2026, 11, day)
                .at(hour, minute, 0, 0)
                .to_zoned_datetime(TimeZone::UTC)
                .unwrap()
        };
        let now = at(25, 15, 0);
        let ms = |zoned: ZonedDateTime| zoned.timestamp().as_millisecond() as u64;
        assert_eq!(relative_time(ms(now.clone()) - 10_000, &now), "just now");
        assert_eq!(relative_time(ms(at(25, 14, 55)), &now), "5 min ago");
        assert_eq!(relative_time(ms(at(25, 12, 0)), &now), "3 h ago");
        assert_eq!(relative_time(ms(at(24, 23, 0)), &now), "yesterday");
        assert_eq!(relative_time(ms(at(21, 9, 0)), &now), "4 days ago");
        assert_eq!(relative_time(ms(at(1, 9, 0)), &now), "2026-11-01");
    }

    #[test]
    fn opened_session_ends_once_no_longer_running() {
        let opened = LlmSession {
            pid: Some(7),
            ..session("claude", "/repo")
        };
        let running = LlmSession {
            name: Some("fix-it".into()),
            is_busy: true,
            ..opened.clone()
        };
        assert_eq!(
            opened_session_now(&opened, std::slice::from_ref(&running), None, 5),
            running
        );
        assert_eq!(
            opened_session_now(&opened, &[], Some(&running), 5),
            LlmSession {
                is_busy: false,
                ended_at_ms: Some(5),
                ..running
            }
        );
        assert_eq!(opened_session_now(&opened, &[], None, 5), opened);
    }

    #[test]
    fn selected_cli_is_the_last_started_else_claude_else_the_first_installed() {
        let installed = ["codex".to_string(), "claude".to_string()];
        assert_eq!(selected_cli(Some("codex"), &installed), Some("codex"));
        assert_eq!(selected_cli(Some("gemini"), &installed), Some("claude"));
        assert_eq!(selected_cli(None, &installed[..1]), Some("codex"));
        assert_eq!(selected_cli(None, &[]), None);
    }

    #[test]
    fn transcript_path_is_named_after_the_start_cwd_and_session_id() {
        let claude = ClaudeConfig {
            config_dir: "/home/me/.claude".into(),
        };
        assert_eq!(
            claude.transcript_path(&parent()),
            Some("/home/me/.claude/projects/-repo/p1.jsonl".into())
        );
        assert_eq!(claude.transcript_path(&session("codex", "/repo")), None);
    }

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    #[test]
    fn reads_subagents_working_or_done_in_a_worktree_still_there() {
        let dir = tempfile::tempdir().unwrap();
        let claude = ClaudeConfig {
            config_dir: dir.path().into(),
        };
        let subagents_dir = claude.project_dir("/repo").join("p1/subagents");
        write(
            &subagents_dir.join("agent-a.meta.json"),
            r#"{"description": "Working"}"#,
        );
        write(
            &subagents_dir.join("agent-b.meta.json"),
            r#"{"description": "Kept", "finished": true, "worktreePath": "/repo/.claude/worktrees/b"}"#,
        );
        write(
            &subagents_dir.join("agent-c.meta.json"),
            r#"{"description": "Removed", "finished": true, "worktreePath": "/repo/.claude/worktrees/c"}"#,
        );

        let mut names: Vec<String> = read_subagents(
            &claude,
            &[parent()],
            &["/repo", "/repo/.claude/worktrees/b"],
        )
        .into_iter()
        .filter_map(|subagent| subagent.name)
        .collect();
        names.sort();
        assert_eq!(names, ["Kept", "Working"]);
    }

    #[test]
    fn reads_ended_sessions_but_the_running_ones_and_their_titles() {
        let dir = tempfile::tempdir().unwrap();
        let claude = ClaudeConfig {
            config_dir: dir.path().into(),
        };
        let project_dir = claude.project_dir("/repo");
        write(
            &project_dir.join("ended.jsonl"),
            "{\"type\":\"ai-title\",\"aiTitle\":\"Fix login\"}\n",
        );
        write(&project_dir.join("running.jsonl"), "");
        let running = LlmSession {
            session_id: Some("running".into()),
            ..session("claude", "/repo")
        };

        let ended = read_ended_sessions(&claude, &["/repo"], &[running]);
        let sessions = &ended["/repo"];
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].session_id.as_deref(), Some("ended"));

        let mut titles = SessionTitles::default();
        titles.refresh(&claude, sessions);
        assert_eq!(titles.title_of(&sessions[0]), Some("Fix login"));
    }
}
