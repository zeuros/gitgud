use gitgud_core::agents::{Subagent, SubagentStatus};

use super::*;

fn pty(id: u64, program: &str, cwd: &str, is_running: bool) -> PtyInfo {
    PtyInfo {
        id: PtyId(id),
        program: program.into(),
        cwd: cwd.into(),
        pid: None,
        is_running,
        exit_code: None,
    }
}

fn session(tool: &str, cwd: &str) -> LlmSession {
    LlmSession {
        tool: tool.into(),
        cwd: cwd.into(),
        ..LlmSession::default()
    }
}

#[test]
fn a_session_shows_gitguds_running_pty_of_its_cli_in_its_folder() {
    let ptys = [
        pty(1, "claude", "/repo", false),
        pty(2, "codex", "/repo", true),
        pty(3, "/usr/bin/claude", "/repo", true),
    ];
    assert_eq!(pty_of(&session("claude", "/repo"), &ptys), Some(PtyId(3)));
    assert_eq!(pty_of(&session("claude", "/other"), &ptys), None);

    let subagent = LlmSession {
        subagent: Some(Subagent {
            parent_session_id: "parent".into(),
            status: SubagentStatus::Working,
            worktree_path: None,
        }),
        ..session("claude", "/repo")
    };
    assert_eq!(pty_of(&subagent, &ptys), None);
}

#[test]
fn a_session_with_a_pid_shows_only_the_pty_with_that_pid() {
    let with_pid = |info: PtyInfo, pid: u32| PtyInfo {
        pid: Some(pid),
        ..info
    };
    let ptys = [with_pid(pty(1, "claude", "/repo", true), 100)];
    let external = LlmSession {
        pid: Some(200),
        ..session("claude", "/repo")
    };
    assert_eq!(pty_of(&external, &ptys), None);
    let started_from_gitgud = LlmSession {
        pid: Some(100),
        ..session("claude", "/repo")
    };
    assert_eq!(pty_of(&started_from_gitgud, &ptys), Some(PtyId(1)));
}

#[test]
fn status_comes_from_the_pty_else_the_session() {
    let agent = |session: Option<LlmSession>| Agent {
        name: "fix".into(),
        worktree_path: "/repo".into(),
        session,
        pty_id: None,
    };
    assert_eq!(status_word(&agent(None), Some(true)), "running");
    assert_eq!(status_word(&agent(None), Some(false)), "exited");
    let busy = LlmSession {
        is_busy: true,
        ..session("claude", "/repo")
    };
    assert_eq!(status_word(&agent(Some(busy.clone())), None), "working");
    let ended = LlmSession {
        ended_at_ms: Some(1),
        ..busy
    };
    assert_eq!(status_word(&agent(Some(ended)), None), "ended");
}

#[test]
fn long_results_show_their_first_lines_until_expanded() {
    assert_eq!(shown_result("a\nb\n", false), "a\nb");
    assert_eq!(shown_result("1\n2\n3\n4\n5", false), "1\n2\n3\n… +2 lines");
    assert_eq!(shown_result("1\n2\n3\n4\n5", true), "1\n2\n3\n4\n5");
}

#[test]
fn toggling_the_open_agent_closes_the_view_and_toggling_another_opens_it() {
    let agent = |name: &str| Agent {
        name: name.into(),
        worktree_path: "/repo".into(),
        session: None,
        pty_id: None,
    };
    let ctx = egui::Context::default();
    let mut view = AgentView::default();
    view.apply(&ctx, AgentViewRequest::Toggle(Box::new(agent("a"))));
    assert!(view.is_open());
    view.apply(&ctx, AgentViewRequest::Toggle(Box::new(agent("b"))));
    assert!(view.is_open());
    view.apply(&ctx, AgentViewRequest::Toggle(Box::new(agent("b"))));
    assert!(!view.is_open());
}
