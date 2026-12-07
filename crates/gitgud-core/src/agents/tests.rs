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
