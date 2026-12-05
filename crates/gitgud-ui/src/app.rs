//! The app's state and frame: repositories, refreshes, git actions, and the window's layout.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use gitgud_core::history::{CommandHistory, git_action};
use gitgud_core::persistence::JsonFile;
use gitgud_core::refresh::{Notice, Refresher};
use gitgud_core::repos::{Action, Refresh, Repos, SavedRepos};
use gitgud_core::settings::Settings;
use gitgud_git::Git;

use crate::toasts::{Toast, Toasts};
use crate::{
    commit_section, diff_view, left_panel, log_table, tabs, theme, titlebar, toolbar, welcome,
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
    Refresh(Refresh),
}

/// What the views read and write while drawing one frame.
pub struct ViewContext<'a> {
    pub repos: &'a Repos,
    pub settings: &'a Settings,
    /// Where git actions, undo and redo record their steps.
    pub history: &'a Arc<CommandHistory>,
    pub is_refreshing: bool,
    pub actions: &'a mut Vec<UiAction>,
    pub toasts: &'a mut Toasts,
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
}

/// Each view's own state, kept between frames.
#[derive(Default)]
pub struct Views {
    pub tabs: tabs::Tabs,
    pub welcome: welcome::Welcome,
    pub toolbar: toolbar::Toolbar,
    pub left_panel: left_panel::LeftPanel,
    pub log_table: log_table::LogTable,
    pub commit_section: commit_section::CommitSection,
    pub diff_view: diff_view::DiffViewState,
}

struct GitActionEnded {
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
    views: Views,
    toasts: Toasts,

    git_actions_running: usize,
    git_action_sender: Sender<GitActionEnded>,
    git_action_receiver: Receiver<GitActionEnded>,
    was_focused: bool,
}

impl App {
    pub fn new(ctx: &egui::Context) -> Self {
        let mut saved_repos_file = JsonFile::in_config_dir("repos.json");
        let saved: SavedRepos = saved_repos_file
            .as_mut()
            .map(JsonFile::load)
            .unwrap_or_default();
        let repaint_ctx = ctx.clone();
        let (git_action_sender, git_action_receiver) = channel();
        let mut app = Self {
            repos: Repos::from_saved(saved),
            refresher: Refresher::new(move || repaint_ctx.request_repaint()),
            settings: Settings::load(),
            history: Arc::default(),
            saved_repos_file,
            views: Views::default(),
            toasts: Toasts::default(),
            git_actions_running: 0,
            git_action_sender,
            git_action_receiver,
            was_focused: true,
        };
        app.refresher.refresh(&mut app.repos, Refresh::All);
        app
    }

    /// The whole window's content.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        self.receive(ui.ctx());

        let mut actions = Vec::new();
        let title = self.repos.current().map_or("GitGud".to_string(), |repo| {
            format!("{} — GitGud", repo.name)
        });
        titlebar::show(ui, &title);
        let mut view = ViewContext {
            repos: &self.repos,
            settings: &self.settings,
            history: &self.history,
            is_refreshing: self.refresher.is_refreshing() || self.git_actions_running > 0,
            actions: &mut actions,
            toasts: &mut self.toasts,
        };
        let views = &mut self.views;
        let palette = theme::palette(ui);

        tabs::show(ui, &mut views.tabs, &mut view);
        let showing_repo = view.repos.current().is_some() && !view.repos.is_new_tab_selected();
        if showing_repo {
            toolbar::show(ui, &mut views.toolbar, &mut view);
            egui::Panel::left("left_panel")
                .resizable(true)
                .default_size(260.0)
                .size_range(160.0..=600.0)
                .frame(egui::Frame::new().fill(palette.background))
                .show(ui, |ui| {
                    left_panel::show(ui, &mut views.left_panel, &mut view)
                });
            egui::Panel::right("commit_section")
                .resizable(true)
                .default_size(380.0)
                .size_range(240.0..=900.0)
                .frame(egui::Frame::new().fill(palette.background))
                .show(ui, |ui| {
                    commit_section::show(ui, &mut views.commit_section, &mut view)
                });
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(palette.background))
                .show(ui, |ui| {
                    if views.commit_section.selected_file.is_some() {
                        diff_view::show(
                            ui,
                            &mut views.diff_view,
                            &mut view,
                            &mut views.commit_section.selected_file,
                        );
                    } else {
                        log_table::show(ui, &mut views.log_table, &mut view);
                    }
                });
        } else {
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(palette.background))
                .show(ui, |ui| welcome::show(ui, &mut views.welcome, &mut view));
        }
        self.toasts.show(ui);
        titlebar::resize_edges(ui.ctx());

        for action in actions {
            self.run(ui.ctx(), action);
        }
    }

    /// Applies what the worker threads finished and what changed on disk; refreshes on window focus.
    fn receive(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|input| input.viewport().focused.unwrap_or(true));
        if focused && !self.was_focused {
            self.refresher.on_window_focus(&mut self.repos);
        }
        self.was_focused = focused;

        while let Ok(ended) = self.git_action_receiver.try_recv() {
            self.git_actions_running -= 1;
            if let Some(error) = ended.error {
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
            UiAction::Repos(action) => self.refresher.apply(&mut self.repos, action),
            UiAction::Refresh(refresh) => self.refresher.refresh(&mut self.repos, refresh),
            UiAction::Git { args, refresh } => {
                let Some(repo) = self.repos.current() else {
                    return;
                };
                let git: Git = repo.git();
                let history = Arc::clone(&self.history);
                let sender = self.git_action_sender.clone();
                let repaint_ctx = ctx.clone();
                self.git_actions_running += 1;
                std::thread::spawn(move || {
                    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
                    let error = git_action(&git, &history, &arg_refs)
                        .err()
                        .map(|error| error.to_string());
                    let _ = sender.send(GitActionEnded {
                        args,
                        refresh,
                        error,
                    });
                    repaint_ctx.request_repaint();
                });
            }
        }
        self.save_repos();
    }

    fn save_repos(&mut self) {
        if let Some(file) = &mut self.saved_repos_file {
            // JsonFile skips the write when nothing changed.
            let _ = file.save(&self.repos.saved());
        }
    }
}
