//! The app's state and frame: repositories, refreshes, git actions, and the window's layout.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use gitgud_core::history::{CommandHistory, git_action_with_env};
use gitgud_core::layout::{Layout, WindowGeometry};
use gitgud_core::persistence::JsonFile;
use gitgud_core::pty::PtySessions;
use gitgud_core::refresh::{Notice, Refresher};
use gitgud_core::repos::{Action, Refresh, Repos, SavedRepos};
use gitgud_core::settings::Settings;
use gitgud_git::Git;

use crate::agent_view::{Agent, AgentViewRequest};
use crate::auto_fetcher::AutoFetcher;
use crate::dialogs::lfs_setup::LfsCheck;
use crate::dialogs::{self, Dialog};
use crate::toasts::{Toast, Toasts};
use crate::{
    agent_view, commit_section, diff_view, left_panel, log_table, shortcuts, splitter, tabs, theme,
    titlebar, toolbar, welcome,
};

/// What a view asks for; [`App`] carries it out after the frame's views are drawn.
#[derive(Clone, Debug, PartialEq)]
pub enum UiAction {
    Repos(Action),
    /// Runs git in the selected repository's worktree on a worker thread, recorded for history and undo.
    /// `refresh` is loaded once it ends; a failure is shown as a toast.
    Git {
        args: Vec<String>,
        refresh: Refresh,
    },
    /// Runs git commands one after the other, as `Git` does, stopping at the first failure.
    GitSteps {
        steps: Vec<Vec<String>>,
        refresh: Refresh,
    },
    /// [`UiAction::Git`] with variables added to git's environment, e.g. a credential from the sign-in dialog.
    GitWithEnv {
        args: Vec<String>,
        refresh: Refresh,
        env: Vec<(String, String)>,
    },
    Refresh(Refresh),
    /// Loads the selected repository's log down to the commits made at this date.
    ExtendLog {
        committer_date_seconds: i64,
    },
    /// Saves the settings and applies them.
    SaveSettings(Box<Settings>),
}

/// What the views read and write while drawing one frame.
pub struct ViewContext<'a> {
    pub repos: &'a Repos,
    pub settings: &'a Settings,
    /// Where git actions, undo and redo record their steps.
    pub history: &'a Arc<CommandHistory>,
    pub is_refreshing: bool,
    /// Each running git action's first step, whichever view started it.
    pub running_git_commands: &'a [Vec<String>],
    pub actions: &'a mut Vec<UiAction>,
    pub toasts: &'a mut Toasts,
    /// The PTY sessions: agents and terminals started from GitGud.
    pub ptys: &'a Arc<PtySessions>,
    /// The dialog to open once the frame is drawn.
    pub opened_dialog: &'a mut Option<Dialog>,
    /// What to open or close in the agent view once the frame is drawn.
    pub agent_view_request: &'a mut Option<AgentViewRequest>,
    /// The repository whose log is picking the commit to fixup with the staged changes.
    pub fixup_picking_repo_id: &'a mut Option<PathBuf>,
}

impl ViewContext<'_> {
    pub fn act(&mut self, action: Action) {
        self.actions.push(UiAction::Repos(action));
    }

    pub fn git(&mut self, args: &[&str], refresh: Refresh) {
        self.actions.push(UiAction::Git {
            args: args.iter().map(|arg| arg.to_string()).collect(),
            refresh,
        });
    }

    pub fn git_steps(&mut self, steps: &[&[&str]], refresh: Refresh) {
        self.actions.push(UiAction::GitSteps {
            steps: steps
                .iter()
                .map(|args| args.iter().map(|arg| arg.to_string()).collect())
                .collect(),
            refresh,
        });
    }

    pub fn open_dialog(&mut self, dialog: Dialog) {
        *self.opened_dialog = Some(dialog);
    }

    /// Shows the agent in place of the log.
    pub fn open_agent(&mut self, agent: Agent) {
        *self.agent_view_request = Some(AgentViewRequest::Open(Box::new(agent)));
    }

    /// Like `open_agent`, but closes the view when it already shows the agent.
    pub fn toggle_agent(&mut self, agent: Agent) {
        *self.agent_view_request = Some(AgentViewRequest::Toggle(Box::new(agent)));
    }

    pub fn close_agent(&mut self) {
        *self.agent_view_request = Some(AgentViewRequest::Close);
    }
}

/// Each view's own state, kept between frames.
#[derive(Default)]
pub struct Views {
    pub titlebar: titlebar::Titlebar,
    pub tabs: tabs::Tabs,
    pub welcome: welcome::Welcome,
    pub toolbar: toolbar::Toolbar,
    pub left_panel: left_panel::LeftPanel,
    pub log_table: log_table::LogTable,
    pub commit_section: commit_section::CommitSection,
    pub diff_view: diff_view::DiffViewState,
    pub agent_view: agent_view::AgentView,
    pub dialogs: dialogs::Dialogs,
    pub shortcuts: shortcuts::Shortcuts,
}

struct GitActionEnded {
    /// The first step's arguments, as listed in `running_git_commands`.
    command: Vec<String>,
    args: Vec<String>,
    refresh: Refresh,
    error: Option<String>,
}

pub struct App {
    repos: Repos,
    refresher: Refresher,
    settings: Settings,
    history: Arc<CommandHistory>,
    saved_repos_file: Option<JsonFile>,
    layout: Layout,
    layout_file: Option<JsonFile>,
    views: Views,
    toasts: Toasts,
    ptys: Arc<PtySessions>,

    auto_fetcher: AutoFetcher,
    /// Each running git action's first step.
    running_git_commands: Vec<Vec<String>>,
    git_action_sender: Sender<GitActionEnded>,
    git_action_receiver: Receiver<GitActionEnded>,
    was_focused: bool,
    /// Whether the repository opened last needs Git LFS set up.
    lfs_check: Option<LfsCheck>,
    fixup_picking_repo_id: Option<PathBuf>,
}

/// `builder` with the window's size, position and maximized state saved last.
pub fn restore_window(builder: egui::ViewportBuilder) -> egui::ViewportBuilder {
    let layout: Layout = JsonFile::in_config_dir("layout.json")
        .as_mut()
        .map(JsonFile::load)
        .unwrap_or_default();
    let Some(window) = layout.window else {
        return builder;
    };
    let builder = builder
        .with_inner_size(window.inner_size)
        .with_maximized(window.maximized);
    match window.outer_position {
        Some(position) => builder.with_position(position),
        None => builder,
    }
}

impl App {
    pub fn new(ctx: &egui::Context) -> Self {
        let mut saved_repos_file = JsonFile::in_config_dir("repos.json");
        let saved: SavedRepos = saved_repos_file
            .as_mut()
            .map(JsonFile::load)
            .unwrap_or_default();
        let mut layout_file = JsonFile::in_config_dir("layout.json");
        let layout: Layout = layout_file.as_mut().map(JsonFile::load).unwrap_or_default();
        let mut views = Views::default();
        views
            .log_table
            .restore_column_shares(layout.log_column_shares.as_deref());
        views
            .left_panel
            .restore_section_shares(layout.left_panel_section_shares.as_deref());
        let repaint_ctx = ctx.clone();
        let pty_repaint_ctx = ctx.clone();
        let (git_action_sender, git_action_receiver) = channel();
        let mut app = Self {
            repos: Repos::from_saved(saved),
            refresher: Refresher::new(move || repaint_ctx.request_repaint()),
            settings: Settings::load(),
            history: Arc::default(),
            saved_repos_file,
            layout,
            layout_file,
            views,
            toasts: Toasts::default(),
            ptys: Arc::new(PtySessions::new(move || pty_repaint_ctx.request_repaint())),
            running_git_commands: Vec::new(),
            git_action_sender,
            git_action_receiver,
            auto_fetcher: AutoFetcher::default(),
            was_focused: true,
            lfs_check: None,
            fixup_picking_repo_id: None,
        };
        ctx.set_zoom_factor(app.settings.zoom_factor as f32);
        app.refresher
            .set_log_commit_count(app.settings.log_commit_count);
        app.refresher.refresh(&mut app.repos, Refresh::All);
        app
    }

    /// The whole window's content.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        self.receive(ui.ctx());
        theme::apply(ui.ctx(), self.settings.theme);

        let mut actions = Vec::new();
        let mut opened_dialog = None;
        let mut agent_view_request = None;
        let mut view = ViewContext {
            repos: &self.repos,
            settings: &self.settings,
            history: &self.history,
            is_refreshing: self.refresher.is_refreshing() || !self.running_git_commands.is_empty(),
            running_git_commands: &self.running_git_commands,
            actions: &mut actions,
            toasts: &mut self.toasts,
            ptys: &self.ptys,
            opened_dialog: &mut opened_dialog,
            agent_view_request: &mut agent_view_request,
            fixup_picking_repo_id: &mut self.fixup_picking_repo_id,
        };
        let views = &mut self.views;
        let palette = theme::palette(ui);

        shortcuts::handle(ui, views, &mut view);
        let is_refreshing = view.is_refreshing;
        titlebar::show(ui, &mut views.titlebar, is_refreshing, |ui, rect| {
            tabs::show(ui, rect, &mut views.tabs, &mut view);
        });
        let showing_repo = view.repos.current().is_some() && !view.repos.is_new_tab_selected();
        if showing_repo {
            toolbar::show(ui, &mut views.toolbar, &mut view);
            // Capped by the window's width, so the log keeps room after a restart in a smaller window.
            let width = ui.available_width();
            // A file's editor spans the left panel too, as 2.x's overlay.
            let showing_file = views.commit_section.selected_file.is_some();
            let left_panel = (!showing_file).then(|| {
                egui::Panel::left("left_panel")
                    .resizable(true)
                    .show_separator_line(false)
                    .default_size(self.layout.left_panel_width.unwrap_or(210.0))
                    .size_range(160.0..=(width * 0.3).clamp(160.0, 600.0))
                    .frame(egui::Frame::new().fill(palette.side_panel))
                    .show(ui, |ui| {
                        left_panel::show(ui, &mut views.left_panel, &mut view)
                    })
            });
            let commit_section = egui::Panel::right("commit_section")
                .resizable(true)
                .show_separator_line(false)
                .default_size(self.layout.commit_section_width.unwrap_or(285.0))
                .size_range(240.0..=(width * 0.45).clamp(240.0, 900.0))
                .frame(egui::Frame::new().fill(palette.side_panel))
                .show(ui, |ui| {
                    commit_section::show(ui, &mut views.commit_section, &mut view)
                });
            if let Some(left_panel) = &left_panel {
                splitter::paint(ui, "left_panel", &left_panel.response, splitter::Side::Left);
                self.layout.left_panel_width = Some(left_panel.response.rect.width());
            }
            splitter::paint(
                ui,
                "commit_section",
                &commit_section.response,
                splitter::Side::Right,
            );
            self.layout.commit_section_width = Some(commit_section.response.rect.width());
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(palette.background))
                .show(ui, |ui| {
                    if views.commit_section.selected_file.is_none() {
                        views.diff_view.merge_editor.close();
                    }
                    if views.commit_section.selected_file.is_some() {
                        diff_view::show(
                            ui,
                            &mut views.diff_view,
                            &mut view,
                            &mut views.commit_section.selected_file,
                        );
                    } else if views.agent_view.is_open() {
                        agent_view::show(ui, &mut views.agent_view, &mut view);
                    } else {
                        log_table::show(ui, &mut views.log_table, &mut view);
                    }
                });
        } else {
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(palette.background))
                .show(ui, |ui| welcome::show(ui, &mut views.welcome, &mut view));
        }
        dialogs::show(ui, &mut views.dialogs, &mut view);
        if let Some(dialog) = opened_dialog {
            views.dialogs.open = Some(dialog);
        }
        if let Some(request) = agent_view_request {
            if matches!(request, AgentViewRequest::Open(_)) {
                views.commit_section.selected_file = None;
            }
            views.agent_view.apply(ui.ctx(), request);
        }
        self.toasts.show(ui);
        titlebar::resize_edges(ui.ctx());

        for action in actions {
            self.run(ui.ctx(), action);
        }
        self.save_layout(ui.ctx());
    }

    /// Applies what the worker threads finished and what changed on disk; refreshes on window focus.
    fn receive(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|input| input.viewport().focused.unwrap_or(true));
        if focused && !self.was_focused {
            self.refresher.on_window_focus(&mut self.repos);
        }
        self.was_focused = focused;

        while let Ok(ended) = self.git_action_receiver.try_recv() {
            if let Some(index) = self
                .running_git_commands
                .iter()
                .position(|command| *command == ended.command)
            {
                self.running_git_commands.remove(index);
            }
            if let Some(error) = ended.error {
                if let Some(dialog) = dialogs::on_git_failed(&ended.args, &ended.refresh, &error) {
                    self.views.dialogs.open = Some(dialog);
                    self.refresher.refresh(&mut self.repos, ended.refresh);
                    continue;
                }
                self.toasts.push(
                    Toast::error(format!(
                        "git {} failed",
                        ended.args.first().map_or("", String::as_str)
                    ))
                    .with_detail(error),
                );
            }
            self.refresher.refresh(&mut self.repos, ended.refresh);
        }

        let (fetched, toast) = self.auto_fetcher.update(
            ctx,
            self.repos.current(),
            self.settings.auto_fetch_interval(),
        );
        if fetched {
            self.refresher
                .refresh(&mut self.repos, Refresh::LogsAndBranches);
        }
        if let Some(toast) = toast {
            self.toasts.push(toast);
        }
        if let Some(dialog) = self.lfs_check.as_ref().and_then(LfsCheck::result) {
            self.lfs_check = None;
            if let Some(dialog) = dialog
                && self.views.dialogs.open.is_none()
            {
                self.views.dialogs.open = Some(Dialog::LfsSetup(dialog));
            }
        }
        self.refresher.receive(&mut self.repos);
        for notice in self.refresher.take_notices() {
            self.toasts.push(match notice {
                Notice::RepoRemoved(path) => Toast::warning(format!(
                    "{} was removed from the disk: its tab was closed",
                    path.display()
                )),
                Notice::GitFailed(error) => Toast::error("Git failed").with_detail(error),
                Notice::WatchFailed(error) => Toast::warning(error).sticky(),
            });
        }
        self.save_repos();
    }

    fn run(&mut self, ctx: &egui::Context, action: UiAction) {
        match action {
            UiAction::Repos(action) => {
                if let Action::OpenRepo(found) = &action {
                    self.lfs_check = Some(LfsCheck::start(ctx, found.worktree_path.clone()));
                }
                self.refresher.apply(&mut self.repos, action)
            }
            UiAction::Refresh(refresh) => self.refresher.refresh(&mut self.repos, refresh),
            UiAction::ExtendLog {
                committer_date_seconds,
            } => self
                .refresher
                .extend_log_to(&mut self.repos, committer_date_seconds),
            UiAction::SaveSettings(settings) => {
                if let Err(error) = settings.save() {
                    self.toasts.push(
                        Toast::error("Couldn't save the settings").with_detail(error.to_string()),
                    );
                }
                if settings.zoom_factor != self.settings.zoom_factor {
                    ctx.set_zoom_factor(settings.zoom_factor as f32);
                }
                let log_commit_count_changed =
                    settings.log_commit_count != self.settings.log_commit_count;
                self.settings = *settings;
                if log_commit_count_changed {
                    self.refresher
                        .set_log_commit_count(self.settings.log_commit_count);
                    self.refresher
                        .refresh(&mut self.repos, Refresh::LogsAndBranches);
                }
            }
            UiAction::Git { args, refresh } => self.run_git(ctx, vec![args], refresh, Vec::new()),
            UiAction::GitSteps { steps, refresh } => self.run_git(ctx, steps, refresh, Vec::new()),
            UiAction::GitWithEnv { args, refresh, env } => {
                self.run_git(ctx, vec![args], refresh, env)
            }
        }
        self.save_repos();
    }

    fn run_git(
        &mut self,
        ctx: &egui::Context,
        steps: Vec<Vec<String>>,
        refresh: Refresh,
        env: Vec<(String, String)>,
    ) {
        let Some(repo) = self.repos.current() else {
            return;
        };
        let git: Git = repo.git();
        let history = Arc::clone(&self.history);
        let sender = self.git_action_sender.clone();
        let repaint_ctx = ctx.clone();
        let command = steps.first().cloned().unwrap_or_default();
        self.running_git_commands.push(command.clone());
        std::thread::spawn(move || {
            let mut ended = GitActionEnded {
                command,
                args: Vec::new(),
                refresh,
                error: None,
            };
            for args in steps {
                let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
                ended.error = git_action_with_env(&git, &history, &arg_refs, &env)
                    .err()
                    .map(|error| error.to_string());
                ended.args = args;
                if ended.error.is_some() {
                    break;
                }
            }
            let _ = sender.send(ended);
            repaint_ctx.request_repaint();
        });
    }

    /// Once a resize ended: saved while dragging, it would be written each frame.
    fn save_layout(&mut self, ctx: &egui::Context) {
        if ctx.input(|input| input.pointer.any_down()) {
            return;
        }
        self.layout.window = window_geometry(ctx, self.layout.window);
        self.layout.log_column_shares = Some(self.views.log_table.column_shares().to_vec());
        self.layout.left_panel_section_shares =
            Some(self.views.left_panel.section_shares().to_vec());
        if let Some(file) = &mut self.layout_file {
            let _ = file.save(&self.layout);
        }
    }

    fn save_repos(&mut self) {
        if let Some(file) = &mut self.saved_repos_file {
            // JsonFile skips the write when nothing changed.
            let _ = file.save(&self.repos.saved());
        }
    }
}

/// The window's geometry now; while maximized or fullscreen, the size and position it returns to.
fn window_geometry(ctx: &egui::Context, saved: Option<WindowGeometry>) -> Option<WindowGeometry> {
    let viewport = ctx.input(|input| input.viewport().clone());
    let maximized = viewport.maximized.unwrap_or(false);
    let restored = !maximized && !viewport.fullscreen.unwrap_or(false);
    if viewport.minimized.unwrap_or(false) || (!restored && saved.is_some()) {
        return saved.map(|saved| WindowGeometry { maximized, ..saved });
    }
    // Not `inner_rect`: it needs the window's position, which Wayland doesn't give.
    Some(WindowGeometry {
        inner_size: ctx.viewport_rect().size().into(),
        outer_position: viewport.outer_rect.map(|rect| rect.min.into()),
        maximized,
    })
}
