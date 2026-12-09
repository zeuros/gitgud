//! What the panel reads off the UI thread: how far the local branches are from their upstream, and the agents
//! running.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use gitgud_core::agents::{ClaudeConfig, LlmSession, SessionTitles, read_sessions, read_subagents};
use gitgud_core::ahead_behind::{AheadBehind, tracked_branch_counts};
use gitgud_core::repos::Repo;

const AGENTS_POLL: Duration = Duration::from_secs(3);

/// A repository's worktree at one revision of its data.
type RepoRevision = (PathBuf, u64);

enum Loaded {
    AheadBehind {
        loaded_for: RepoRevision,
        counts_by_branch_name: HashMap<String, AheadBehind>,
    },
    Agents {
        sessions: Vec<LlmSession>,
        subagents: Vec<LlmSession>,
        titles: SessionTitles,
    },
}

/// Where the counts are kept for the menus, the log's included.
const COUNTS_ID: &str = "tracked branch counts";

/// How far each local branch with an upstream is from it, as the left panel last read.
pub fn tracked_counts(ctx: &egui::Context) -> Arc<HashMap<String, AheadBehind>> {
    ctx.data(|data| data.get_temp(egui::Id::NULL.with(COUNTS_ID)))
        .unwrap_or_default()
}

pub struct Background {
    counts_by_branch_name: Arc<HashMap<String, AheadBehind>>,
    requested_counts_for: Option<RepoRevision>,

    sessions: Vec<LlmSession>,
    subagents: Vec<LlmSession>,
    titles: SessionTitles,
    is_reading_agents: bool,
    last_agents_poll: Option<Instant>,
    /// Counts the changes to the agents, as `Repo::revision` does.
    agents_revision: u64,

    sender: Sender<Loaded>,
    receiver: Receiver<Loaded>,
}

impl Default for Background {
    fn default() -> Self {
        let (sender, receiver) = channel();
        Self {
            counts_by_branch_name: Arc::default(),
            requested_counts_for: None,
            sessions: Vec::new(),
            subagents: Vec::new(),
            titles: SessionTitles::default(),
            is_reading_agents: false,
            last_agents_poll: None,
            agents_revision: 0,
            sender,
            receiver,
        }
    }
}

impl Background {
    pub fn ahead_behind(&self, local_branch_name: &str) -> Option<AheadBehind> {
        self.counts_by_branch_name.get(local_branch_name).copied()
    }

    pub fn sessions(&self) -> &[LlmSession] {
        &self.sessions
    }

    pub fn subagents(&self) -> &[LlmSession] {
        &self.subagents
    }

    pub fn agents_revision(&self) -> u64 {
        self.agents_revision
    }

    /// Claude's title of the session, if read yet.
    pub fn title_of(&self, session: &LlmSession) -> Option<&str> {
        self.titles.title_of(session)
    }

    /// Takes what the workers loaded, and starts those `repo` now needs.
    pub fn update(&mut self, ctx: &egui::Context, repo: &Repo) {
        while let Ok(loaded) = self.receiver.try_recv() {
            self.receive(loaded);
        }
        let counts = Arc::clone(&self.counts_by_branch_name);
        ctx.data_mut(|data| data.insert_temp(egui::Id::NULL.with(COUNTS_ID), counts));

        let repo_revision = (repo.cwd().to_path_buf(), repo.revision());
        if self.requested_counts_for.as_ref() != Some(&repo_revision) {
            if self
                .requested_counts_for
                .as_ref()
                .is_some_and(|(cwd, _)| *cwd != repo_revision.0)
            {
                self.counts_by_branch_name = Arc::default();
            }
            self.requested_counts_for = Some(repo_revision.clone());
            let git = repo.git();
            let branches = repo.data().branches.clone();
            self.spawn(ctx, move || Loaded::AheadBehind {
                loaded_for: repo_revision,
                counts_by_branch_name: tracked_branch_counts(&git, &branches),
            });
        }

        let poll_due = self
            .last_agents_poll
            .is_none_or(|last_poll| last_poll.elapsed() >= AGENTS_POLL);
        if poll_due && !self.is_reading_agents {
            self.is_reading_agents = true;
            self.last_agents_poll = Some(Instant::now());
            let mut titles = self.titles.clone();
            let worktree_paths: Vec<String> = repo
                .data()
                .worktrees
                .iter()
                .map(|worktree| worktree.path.clone())
                .collect();
            self.spawn(ctx, move || {
                let claude = ClaudeConfig::from_env().unwrap_or(ClaudeConfig {
                    config_dir: PathBuf::new(),
                });
                let worktree_paths: Vec<&str> = worktree_paths.iter().map(String::as_str).collect();
                let sessions = read_sessions(&claude);
                let subagents = read_subagents(&claude, &sessions, &worktree_paths);
                let all_sessions: Vec<LlmSession> =
                    sessions.iter().chain(&subagents).cloned().collect();
                titles.refresh(&claude, &all_sessions);
                Loaded::Agents {
                    sessions,
                    subagents,
                    titles,
                }
            });
        }
        ctx.request_repaint_after(AGENTS_POLL);
    }

    fn receive(&mut self, loaded: Loaded) {
        match loaded {
            Loaded::AheadBehind {
                loaded_for,
                counts_by_branch_name,
            } => {
                if self.requested_counts_for.as_ref() == Some(&loaded_for) {
                    self.counts_by_branch_name = Arc::new(counts_by_branch_name);
                }
            }
            Loaded::Agents {
                sessions,
                subagents,
                titles,
            } => {
                self.is_reading_agents = false;
                if sessions != self.sessions
                    || subagents != self.subagents
                    || titles.titles_by_session_id != self.titles.titles_by_session_id
                {
                    self.agents_revision += 1;
                }
                self.sessions = sessions;
                self.subagents = subagents;
                self.titles = titles;
            }
        }
    }

    fn spawn(&self, ctx: &egui::Context, load: impl FnOnce() -> Loaded + Send + 'static) {
        let sender = self.sender.clone();
        let repaint_ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(load());
            repaint_ctx.request_repaint();
        });
    }
}
