//! Claude Code's files: session status, subagents, ended sessions.

use super::*;

pub(super) fn string_field(json: &Value, key: &str) -> Option<String> {
    json[key].as_str().map(String::from)
}

pub(super) fn parse_object(json: &str) -> Option<Value> {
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

pub(super) fn read_claude_status(claude: &ClaudeConfig, pid: u32) -> Option<ClaudeStatus> {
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
pub(super) fn files_ending_with(dir: &Path, suffix: &str) -> Vec<(String, PathBuf)> {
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
