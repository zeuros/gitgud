//! Sessions matched to worktrees, and the CLI to start.

use super::*;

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

pub(super) fn is_inside(path: &str, dir: &str) -> bool {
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
