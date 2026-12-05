//! An agent, in place of the log: the terminal of one started from GitGud, else Claude's transcript of it.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Weak};
use std::time::Duration;

use egui::{Label, RichText, Sense};
use gitgud_core::agents::{AgentStatus, ClaudeConfig, LlmSession, agent_status};
use gitgud_core::pty::{PtyId, PtyInfo};
use gitgud_core::transcript::{self, Transcript, TranscriptChunk, TranscriptEntry};

use crate::app::ViewContext;
use crate::fonts;
use crate::terminal::{self, TerminalView};

const TRANSCRIPT_POLL: Duration = Duration::from_secs(1);
const COLLAPSED_RESULT_LINES: usize = 3;
/// Entries drawn, the last ones: "Show earlier" draws as many more.
const SHOWN_ENTRIES_STEP: usize = 300;

const BULLET: &str = "\u{f111}";
const STOP: &str = "\u{f04d}";

/// An agent to show.
#[derive(Clone, Debug, PartialEq)]
pub struct Agent {
    pub name: String,
    pub worktree_path: String,
    /// The session found running or ended; `None` for an agent GitGud just started.
    pub session: Option<LlmSession>,
    /// Its PTY session, for an agent started from GitGud.
    pub pty_id: Option<PtyId>,
}

impl Agent {
    /// A session from the agents list, shown in its PTY session when GitGud runs it.
    pub fn of_session(
        session: &LlmSession,
        name: String,
        worktree_path: String,
        ptys: &[PtyInfo],
    ) -> Self {
        Self {
            name,
            worktree_path,
            session: Some(session.clone()),
            pty_id: pty_of(session, ptys),
        }
    }
}

/// What a view asks of the agent view, carried out once the frame is drawn.
#[derive(Clone, Debug, PartialEq)]
pub enum AgentViewRequest {
    Open(Box<Agent>),
    Close,
}

#[derive(Default)]
pub struct AgentView {
    opened: Option<OpenedAgent>,
}

struct OpenedAgent {
    agent: Agent,
    terminal: TerminalView,
    /// Claude's transcript, for an agent GitGud doesn't run.
    transcript: Option<TranscriptFeed>,
}

/// A transcript read as it grows, on a thread that stops once the feed is dropped.
struct TranscriptFeed {
    transcript: Transcript,
    chunks: Receiver<TranscriptChunk>,
    _alive: Arc<()>,
    expanded_tool_ids: HashSet<String>,
    shown_entry_count: usize,
}

impl AgentView {
    pub fn is_open(&self) -> bool {
        self.opened.is_some()
    }

    pub fn apply(&mut self, ctx: &egui::Context, request: AgentViewRequest) {
        match request {
            AgentViewRequest::Close => self.opened = None,
            AgentViewRequest::Open(agent) => {
                let agent = *agent;
                if self
                    .opened
                    .as_ref()
                    .is_some_and(|opened| opened.agent == agent)
                {
                    return;
                }
                let transcript_path = match (&agent.pty_id, &agent.session) {
                    (None, Some(session)) => {
                        ClaudeConfig::from_env().and_then(|claude| claude.transcript_path(session))
                    }
                    _ => None,
                };
                self.opened = Some(OpenedAgent {
                    agent,
                    terminal: TerminalView::default(),
                    transcript: transcript_path.map(|path| TranscriptFeed::follow(path, ctx)),
                });
            }
        }
    }
}

impl TranscriptFeed {
    fn follow(path: PathBuf, ctx: &egui::Context) -> Self {
        let (sender, chunks) = channel();
        let alive = Arc::new(());
        let weak_alive: Weak<()> = Arc::downgrade(&alive);
        let repaint_ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut next_byte = 0;
            let mut read_modified_ms = None;
            while weak_alive.strong_count() > 0 {
                let modified_ms = transcript::modified_ms(&path);
                if modified_ms.is_some()
                    && modified_ms != read_modified_ms
                    && let Ok(chunk) = transcript::read_chunk(&path, next_byte)
                {
                    read_modified_ms = modified_ms;
                    next_byte = chunk.next_byte;
                    if sender.send(chunk).is_err() {
                        return;
                    }
                    repaint_ctx.request_repaint();
                }
                std::thread::sleep(TRANSCRIPT_POLL);
            }
        });
        Self {
            transcript: Transcript::default(),
            chunks,
            _alive: alive,
            expanded_tool_ids: HashSet::new(),
            shown_entry_count: SHOWN_ENTRIES_STEP,
        }
    }
}

/// The PTY session running the agent: GitGud's running session of its CLI in its folder. None for a subagent,
/// which runs inside its parent.
pub fn pty_of(session: &LlmSession, ptys: &[PtyInfo]) -> Option<PtyId> {
    if session.subagent.is_some() {
        return None;
    }
    ptys.iter()
        .find(|info| {
            let program_name = Path::new(&info.program)
                .file_stem()
                .and_then(|name| name.to_str());
            info.is_running
                && program_name == Some(session.tool.as_str())
                && info.cwd == Path::new(&session.cwd)
        })
        .map(|info| info.id)
}

/// The agent's status in the header: its PTY session's, else its session's as last seen.
fn status_word(agent: &Agent, pty_is_running: Option<bool>) -> &'static str {
    match (pty_is_running, &agent.session) {
        (Some(true), _) => "running",
        (Some(false), _) => "exited",
        (None, Some(session)) if session.ended_at_ms.is_some() => "ended",
        (None, Some(session)) => match agent_status(session) {
            AgentStatus::Working => "working",
            AgentStatus::Waiting => "needs you",
            AgentStatus::Running => "running",
            AgentStatus::Done => "done",
            AgentStatus::Stopped => "stopped",
        },
        (None, None) => "exited",
    }
}

/// A tool's output: its first lines unless expanded.
fn shown_result(text: &str, is_expanded: bool) -> String {
    let lines: Vec<&str> = text.trim_end().lines().collect();
    if is_expanded || lines.len() <= COLLAPSED_RESULT_LINES {
        return lines.join("\n");
    }
    format!(
        "{}\n… +{} lines",
        lines[..COLLAPSED_RESULT_LINES].join("\n"),
        lines.len() - COLLAPSED_RESULT_LINES
    )
}

pub fn show(ui: &mut egui::Ui, state: &mut AgentView, view: &mut ViewContext) {
    let Some(opened) = &mut state.opened else {
        return;
    };
    let palette = crate::theme::palette(ui);
    let pty_info = opened
        .agent
        .pty_id
        .and_then(|id| view.ptys.list().into_iter().find(|info| info.id == id));
    let pty_is_running = opened
        .agent
        .pty_id
        .map(|_| pty_info.as_ref().is_some_and(|info| info.is_running));

    let mut is_closed = false;
    egui::Frame::new()
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&opened.agent.name).strong());
                ui.label(
                    RichText::new(status_word(&opened.agent, pty_is_running))
                        .color(palette.text_muted),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(egui::Button::new(fonts::CLOSE).frame(false))
                        .on_hover_text("Close")
                        .clicked()
                    {
                        is_closed = true;
                    }
                    if let (Some(id), Some(true)) = (opened.agent.pty_id, pty_is_running)
                        && ui
                            .add(egui::Button::new(RichText::new(STOP).color(palette.danger)))
                            .on_hover_text("Stop this agent")
                            .clicked()
                    {
                        view.ptys.kill(id);
                    }
                    ui.add(
                        Label::new(
                            RichText::new(&opened.agent.worktree_path).color(palette.text_muted),
                        )
                        .truncate(),
                    );
                });
            });
        });
    ui.separator();
    if is_closed {
        state.opened = None;
        return;
    }

    if let Some(id) = opened.agent.pty_id {
        terminal::show(ui, &mut opened.terminal, view.ptys, id);
        return;
    }
    let Some(feed) = &mut opened.transcript else {
        ui.weak("Only Claude Code sessions have a transcript GitGud can show");
        return;
    };
    show_transcript(ui, feed, palette);
}

fn show_transcript(ui: &mut egui::Ui, feed: &mut TranscriptFeed, palette: &crate::theme::Palette) {
    while let Ok(chunk) = feed.chunks.try_recv() {
        feed.transcript.append(chunk);
    }
    let entries = &feed.transcript.entries;
    let hidden_count = entries.len().saturating_sub(feed.shown_entry_count);
    let mut toggled_tool_id = None;
    let mut shows_earlier = false;
    egui::ScrollArea::vertical()
        .id_salt("agent_transcript")
        .auto_shrink(false)
        .stick_to_bottom(true)
        .show(ui, |ui| {
            egui::Frame::new()
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    if hidden_count > 0 {
                        shows_earlier = ui
                            .link(format!("Show earlier ({hidden_count} more)"))
                            .clicked();
                    }
                    if entries.is_empty() {
                        ui.weak("No message yet");
                    }
                    for entry in &entries[hidden_count..] {
                        match entry {
                            TranscriptEntry::Prompt(text) => {
                                ui.add_space(6.0);
                                ui.add(
                                    Label::new(
                                        RichText::new(format!("> {text}"))
                                            .color(palette.text_strong)
                                            .background_color(palette.surface),
                                    )
                                    .wrap(),
                                );
                            }
                            TranscriptEntry::Text(text) => {
                                bullet_row(ui, palette.text, RichText::new(text));
                            }
                            TranscriptEntry::Tool(tool) => {
                                let is_error =
                                    tool.result.as_ref().is_some_and(|result| result.is_error);
                                let bullet_color = if is_error {
                                    palette.danger
                                } else {
                                    palette.success
                                };
                                bullet_row(
                                    ui,
                                    bullet_color,
                                    RichText::new(format!("{}({})", tool.name, tool.summary))
                                        .strong(),
                                );
                                if let Some(result) = &tool.result {
                                    let is_expanded = feed.expanded_tool_ids.contains(&tool.id);
                                    let text =
                                        format!("└ {}", shown_result(&result.text, is_expanded));
                                    let response = ui
                                        .indent(&tool.id, |ui| {
                                            ui.add(
                                                Label::new(
                                                    RichText::new(text)
                                                        .monospace()
                                                        .color(palette.text_muted),
                                                )
                                                .wrap()
                                                .sense(Sense::click()),
                                            )
                                        })
                                        .inner
                                        .on_hover_text("Show more or less");
                                    if response.clicked() {
                                        toggled_tool_id = Some(tool.id.clone());
                                    }
                                }
                            }
                        }
                    }
                });
        });
    if shows_earlier {
        feed.shown_entry_count += SHOWN_ENTRIES_STEP;
    }
    if let Some(tool_id) = toggled_tool_id
        && !feed.expanded_tool_ids.remove(&tool_id)
    {
        feed.expanded_tool_ids.insert(tool_id);
    }
}

fn bullet_row(ui: &mut egui::Ui, bullet_color: egui::Color32, text: RichText) {
    ui.horizontal_top(|ui| {
        ui.label(RichText::new(BULLET).size(8.0).color(bullet_color));
        ui.add(Label::new(text).wrap());
    });
}

#[cfg(test)]
mod tests {
    use gitgud_core::agents::{Subagent, SubagentStatus};

    use super::*;

    fn pty(id: u64, program: &str, cwd: &str, is_running: bool) -> PtyInfo {
        PtyInfo {
            id: PtyId(id),
            program: program.into(),
            cwd: cwd.into(),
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
}
