//! Session labels, status and relative times.

use super::*;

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

pub(super) fn zoned(time_ms: u64, time_zone: &TimeZone) -> ZonedDateTime {
    Timestamp::from_millisecond(time_ms as i64)
        .unwrap_or_default()
        .to_zoned_datetime(time_zone.clone())
}

pub(super) fn format_ms(time_ms: u64, time_zone: &TimeZone, format: &str) -> String {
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
