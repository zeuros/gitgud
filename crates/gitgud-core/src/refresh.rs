//! Loads git data into the repositories on worker threads, and follows the selected worktree's changes.
//!
//! Each load runs on its own thread and sends its result through a channel; [`Refresher::receive`], called each
//! frame, applies them. Each query (status, log and refs…) of a repository has a generation: a newer load of the same
//! query drops the result of an older one still running.
//! The selected worktree is watched: its files changing refresh the status; git's state (refs, HEAD…) changing after
//! the log loaded, as git commands run elsewhere do, refreshes everything.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::SystemTime;

use gitgud_git::Git;
use gitgud_git::branch::{Branch, branches, detached_head_sha};
use gitgud_git::commit::Commit;
use gitgud_git::log::{log, read_commits};
use gitgud_git::operation::{GitOperation, operation_in_progress};
use gitgud_git::remote::{Remote, remotes};
use gitgud_git::stash::{Stash, stashes};
use gitgud_git::status::{WorkDirStatus, status};
use gitgud_git::tag::{Tag, remote_tags, tags};
use gitgud_git::worktree::{Worktree, worktrees};

use crate::graph::LogGraphs;
use crate::repos::{Action, Refresh, Repo, Repos};
use crate::watcher::{Watch, WatchError, WatchEvent, WatchOptions, watch};

mod load;

pub use load::log_refs;
mod watch;

/// Git's state is watched apart. node_modules is skipped even when git doesn't ignore it: it can exhaust the watch
/// limit. Generic names (build, dist, cache…) are left to the ignore rules: they may be source folders.
const WORKING_TREE_IGNORED_DIRS: [&str; 2] = [".git", "node_modules"];
/// Git's own storage, which the app doesn't show. Anchored: refs/heads/feature/hooks is a branch.
const COMMON_DIR_IGNORED_DIRS: [&str; 5] = ["/objects", "/logs", "/lfs", "/modules", "/hooks"];

/// What the user is told, as toasts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// The repository's folder was removed from the disk: its tab was closed.
    RepoRemoved(PathBuf),
    GitFailed(String),
    /// The selected worktree can't be watched (told once per worktree opened).
    WatchFailed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Query {
    Status,
    LogsAndBranches,
}

/// A log and what the views derive from it, computed on the worker.
struct LoadedLog {
    commits: Vec<Commit>,
    search_texts: Vec<String>,
    graphs: LogGraphs,
}

struct LogsAndBranches {
    log: LoadedLog,
    /// The commit count this load was extended to, past the setting's, to show older commits.
    extended_log_commit_count: Option<usize>,
    branches: Vec<Branch>,
    detached_head_sha: Option<String>,
    stashes: Vec<Stash>,
    tags: Vec<Tag>,
    worktrees: Vec<Worktree>,
    remotes: Vec<Remote>,
    /// The remote tags whose commits the log includes.
    remote_tags_in_log: Vec<Tag>,
}

enum Update {
    Status {
        work_dir_status: WorkDirStatus,
        operation_in_progress: Option<GitOperation>,
    },
    LogsAndBranches(Box<LogsAndBranches>),
    /// The log is reloaded when a remote tag points to a commit it didn't include.
    RemoteTags {
        remote_tags: Vec<Tag>,
        log: Option<LoadedLog>,
    },
}

enum WorktreeChange {
    Files,
    GitState(Vec<String>),
}

enum Message {
    Loaded {
        repo_id: PathBuf,
        query: Query,
        generation: u64,
        update: gitgud_git::Result<Update>,
    },
    WatchStarted {
        generation: u64,
        watch: Watch,
    },
    Changed {
        generation: u64,
        change: WorktreeChange,
    },
    WatchFailed {
        generation: u64,
        error: WatchError,
    },
}

/// The worktree being watched, `generation` telling its messages from those of the one watched before.
struct WatchedWorktree {
    cwd: PathBuf,
    generation: u64,
    watches: Vec<Watch>,
    error_shown: bool,
}

pub struct Refresher {
    sender: Sender<Message>,
    receiver: Receiver<Message>,
    request_repaint: Arc<dyn Fn() + Send + Sync>,
    generations: HashMap<(PathBuf, Query), u64>,
    last_generation: u64,
    loads_running: usize,
    /// When each repository's log started loading: older writes to git's state were the app's own.
    log_loaded_at: HashMap<PathBuf, SystemTime>,
    watched: Option<WatchedWorktree>,
    notices: Vec<Notice>,
    log_commit_count: usize,
    /// The repositories whose log was extended past `log_commit_count`, and to how many commits.
    log_commit_count_by_repo: HashMap<PathBuf, usize>,
}

impl Refresher {
    /// `request_repaint` is called from worker threads once a result is ready for `receive`.
    pub fn new(request_repaint: impl Fn() + Send + Sync + 'static) -> Self {
        let (sender, receiver) = channel();
        Self {
            sender,
            receiver,
            request_repaint: Arc::new(request_repaint),
            generations: HashMap::new(),
            last_generation: 0,
            loads_running: 0,
            log_loaded_at: HashMap::new(),
            watched: None,
            notices: Vec::new(),
            log_commit_count: crate::settings::DEFAULT_LOG_COMMIT_COUNT,
            log_commit_count_by_repo: HashMap::new(),
        }
    }

    /// How many commits the next log loads read.
    pub fn set_log_commit_count(&mut self, log_commit_count: usize) {
        self.log_commit_count = log_commit_count;
    }

    /// How many commits `repo_id`'s log loads read: the setting's, or more once extended.
    fn log_commit_count_of(&self, repo_id: &Path) -> usize {
        let extended = self.log_commit_count_by_repo.get(repo_id).copied();
        extended.unwrap_or(0).max(self.log_commit_count)
    }

    pub fn is_refreshing(&self) -> bool {
        self.loads_running > 0
    }

    /// What to tell the user since the last call.
    pub fn take_notices(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.notices)
    }

    /// Applies a UI action, then loads what it made outdated.
    pub fn apply(&mut self, repos: &mut Repos, action: Action) {
        if let Some(refresh) = repos.apply(action) {
            self.refresh(repos, refresh);
        }
    }

    /// Reloads the selected repository's `refresh` part.
    pub fn refresh(&mut self, repos: &mut Repos, refresh: Refresh) {
        if refresh == Refresh::All {
            self.close_removed_repo(repos);
        }
        let Some(repo) = repos.current() else { return };
        match refresh {
            Refresh::All => {
                self.load_status(repo);
                self.load_logs_and_branches(repo);
            }
            Refresh::Status => self.load_status(repo),
            Refresh::LogsAndBranches => self.load_logs_and_branches(repo),
        }
    }

    /// An editor may have changed files while the window was in the background; git commands run elsewhere are seen
    /// by the git state watch.
    pub fn on_window_focus(&mut self, repos: &mut Repos) {
        self.refresh(repos, Refresh::Status);
    }

    /// Applies the loads ended and the watched changes since the last call; watches the selected worktree.
    pub fn receive(&mut self, repos: &mut Repos) {
        while let Ok(message) = self.receiver.try_recv() {
            match message {
                Message::Loaded {
                    repo_id,
                    query,
                    generation,
                    update,
                } => {
                    self.loads_running -= 1;
                    let is_latest =
                        self.generations.get(&(repo_id.clone(), query)) == Some(&generation);
                    if is_latest {
                        self.save(repos, &repo_id, generation, update);
                    }
                }
                Message::WatchStarted { generation, watch } => {
                    if let Some(watched) = self.watched_at(generation) {
                        watched.watches.push(watch);
                    }
                }
                Message::Changed { generation, change } => {
                    if self.watched_at(generation).is_some() {
                        self.on_worktree_change(repos, change);
                    }
                }
                Message::WatchFailed { generation, error } => {
                    let Some(watched) = self.watched_at(generation) else {
                        continue;
                    };
                    if !watched.error_shown {
                        watched.error_shown = true;
                        let message = error.user_message(&watched.cwd);
                        self.notices.push(Notice::WatchFailed(message));
                    }
                }
            }
        }
        self.watch_selected_worktree(repos);
    }

    fn close_removed_repo(&mut self, repos: &mut Repos) {
        if let Some(removed_repo_id) = repos.close_removed_repo() {
            self.notices.push(Notice::RepoRemoved(removed_repo_id));
        }
        repos.leave_removed_worktree();
    }
}

#[cfg(test)]
mod tests;
