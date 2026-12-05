//! Starts an LLM CLI in a new linked worktree, on a task.

use std::collections::HashSet;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use gitgud_core::agent_worktree::{
    CommitStyles, add_agent_worktree, agent_task_name, ask_task_name, with_commit_styles,
};
use gitgud_core::agents::{LLM_CLIS, find_programs, selected_cli};
use gitgud_core::pty::{PtyId, PtySessions, SpawnOptions};
use gitgud_core::repos::Refresh;
use gitgud_core::settings::Settings;
use gitgud_git::Git;

use crate::agent_view::Agent;
use crate::app::{UiAction, ViewContext};
use crate::toasts::Toast;

const TERMINAL_COLUMNS: u16 = 120;
const TERMINAL_ROWS: u16 = 32;

pub struct NewAgent {
    task: String,
    installed_clis: Vec<String>,
    cli: Option<String>,
    in_new_worktree: bool,
    has_focused_task: bool,
    /// The worker naming the task, creating the worktree and starting the CLI.
    starting: Option<Receiver<Result<StartedAgent, String>>>,
}

impl Default for NewAgent {
    fn default() -> Self {
        Self::new(None)
    }
}

struct StartedAgent {
    cli: String,
    name: String,
    worktree_path: String,
    pty_id: PtyId,
}

/// What the worker needs, read from the repository when Start is clicked.
struct StartRequest {
    git: Git,
    main_worktree_path: String,
    cwd: String,
    branch_names: HashSet<String>,
    cli: String,
    task: String,
    prompt: String,
    in_new_worktree: bool,
    can_ask_claude: bool,
}

impl NewAgent {
    /// Finds the installed CLIs; selects the last one started, else Claude.
    pub fn new(last_agent_cli: Option<&str>) -> Self {
        let installed_clis = find_programs(LLM_CLIS);
        let cli = selected_cli(last_agent_cli, &installed_clis).map(String::from);
        Self {
            task: String::new(),
            installed_clis,
            cli,
            in_new_worktree: true,
            has_focused_task: false,
            starting: None,
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, view: &mut ViewContext) -> bool {
        if let Some(receiver) = &self.starting {
            match receiver.try_recv() {
                Ok(Ok(started)) => {
                    on_started(view, started);
                    return true;
                }
                Ok(Err(error)) => {
                    view.toasts
                        .push(Toast::error("Couldn't start the agent").with_detail(error));
                    self.starting = None;
                }
                Err(TryRecvError::Disconnected) => self.starting = None,
                Err(TryRecvError::Empty) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(if self.in_new_worktree {
                            "Naming the task and creating its worktree…"
                        } else {
                            "Starting…"
                        });
                    });
                    return false;
                }
            }
        }

        let Some(cli) = self.cli.clone() else {
            ui.label("No LLM CLI found on PATH: install Claude Code, Codex, Gemini CLI…");
            return ui.button("Close").clicked();
        };
        ui.weak(if self.in_new_worktree {
            "The agent works on it in a new worktree and branch, named after the task, from HEAD."
        } else {
            "The agent works on it in this worktree."
        });
        ui.add_space(6.0);
        let task_response = ui.add(
            egui::TextEdit::multiline(&mut self.task)
                .hint_text("What should the agent do?")
                .desired_rows(6)
                .desired_width(f32::INFINITY),
        );
        if !self.has_focused_task {
            task_response.request_focus();
            self.has_focused_task = true;
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label("CLI");
            egui::ComboBox::from_id_salt("new_agent_cli")
                .selected_text(&cli)
                .show_ui(ui, |ui| {
                    for installed in &self.installed_clis {
                        ui.selectable_value(&mut self.cli, Some(installed.clone()), installed);
                    }
                });
        });
        ui.checkbox(&mut self.in_new_worktree, "In a new worktree");

        let task = self.task.trim().to_string();
        let can_start = !task.is_empty() || !self.in_new_worktree;
        let mut is_cancelled = false;
        let mut is_started = can_start
            && task_response.has_focus()
            && ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
        ui.add_space(6.0);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            is_started |= ui
                .add_enabled(can_start, egui::Button::new("Start"))
                .on_hover_text("Ctrl+Enter")
                .clicked();
            is_cancelled = ui.button("Cancel").clicked();
        });
        if is_cancelled {
            return true;
        }
        let can_ask_claude = self
            .installed_clis
            .iter()
            .any(|installed| installed == "claude");
        if is_started
            && let Some(request) =
                start_request(view, cli, task, self.in_new_worktree, can_ask_claude)
        {
            self.starting = Some(start(request, Arc::clone(view.ptys), ui.ctx().clone()));
        }
        false
    }
}

fn start_request(
    view: &ViewContext,
    cli: String,
    task: String,
    in_new_worktree: bool,
    can_ask_claude: bool,
) -> Option<StartRequest> {
    let repo = view.repos.current()?;
    let styles = CommitStyles {
        gitmoji: view.settings.agent_uses_gitmoji,
        conventional_commits: view.settings.agent_uses_conventional_commits,
    };
    let prompt = if task.is_empty() {
        String::new()
    } else {
        with_commit_styles(&task, styles)
    };
    Some(StartRequest {
        git: repo.git(),
        main_worktree_path: repo.id.to_string_lossy().into_owned(),
        cwd: repo.cwd().to_string_lossy().into_owned(),
        branch_names: repo
            .data()
            .branches
            .iter()
            .map(|branch| branch.name.clone())
            .collect(),
        can_ask_claude,
        cli,
        task,
        prompt,
        in_new_worktree,
    })
}

/// Names the task, creates its worktree, then starts the CLI there, on a worker thread.
fn start(
    request: StartRequest,
    ptys: Arc<PtySessions>,
    ctx: egui::Context,
) -> Receiver<Result<StartedAgent, String>> {
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let _ = sender.send(start_agent(request, &ptys));
        ctx.request_repaint();
    });
    receiver
}

fn start_agent(request: StartRequest, ptys: &PtySessions) -> Result<StartedAgent, String> {
    let (name, worktree_path) = if request.in_new_worktree {
        let answer = if request.can_ask_claude {
            ask_task_name(&request.task)
        } else {
            String::new()
        };
        let task_name = agent_task_name(&answer, &request.task);
        let added = add_agent_worktree(
            &request.git,
            &request.main_worktree_path,
            &request.branch_names,
            &task_name,
        )
        .map_err(|error| error.to_string())?;
        (added.branch_name, added.worktree_path)
    } else {
        (request.cli.clone(), request.cwd)
    };
    let pty_id = ptys
        .spawn(SpawnOptions {
            program: request.cli.clone(),
            args: task_args(&request.cli, &request.prompt),
            cwd: worktree_path.clone().into(),
            env: Vec::new(),
            cols: TERMINAL_COLUMNS,
            rows: TERMINAL_ROWS,
        })
        .map_err(|error| format!("{} didn't start: {error}", request.cli))?;
    Ok(StartedAgent {
        cli: request.cli,
        name,
        worktree_path,
        pty_id,
    })
}

/// The CLI's arguments starting an interactive session on the task.
fn task_args(cli: &str, prompt: &str) -> Vec<String> {
    if prompt.is_empty() {
        return Vec::new();
    }
    match cli {
        "gemini" | "qwen" => vec!["-i".into(), prompt.into()],
        _ => vec![prompt.into()],
    }
}

fn on_started(view: &mut ViewContext, started: StartedAgent) {
    view.toasts.push(Toast::success(format!(
        "{} started in {}",
        started.cli, started.worktree_path
    )));
    view.actions.push(UiAction::Refresh(Refresh::All));
    if view.settings.last_agent_cli.as_deref() != Some(started.cli.as_str()) {
        view.actions.push(UiAction::SaveSettings(Box::new(Settings {
            last_agent_cli: Some(started.cli.clone()),
            ..view.settings.clone()
        })));
    }
    view.open_agent(Agent {
        name: started.name,
        worktree_path: started.worktree_path,
        session: None,
        pty_id: Some(started.pty_id),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_task_is_the_clis_prompt() {
        assert_eq!(task_args("claude", "Fix it"), ["Fix it"]);
        assert_eq!(task_args("gemini", "Fix it"), ["-i", "Fix it"]);
        assert!(task_args("codex", "").is_empty());
    }
}
