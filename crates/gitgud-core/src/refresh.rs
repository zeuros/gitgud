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
use gitgud_git::log::log;
use gitgud_git::operation::{GitOperation, operation_in_progress};
use gitgud_git::remote::{Remote, remotes};
use gitgud_git::stash::{Stash, stashes};
use gitgud_git::status::{WorkDirStatus, status};
use gitgud_git::tag::{Tag, remote_tags, tags};
use gitgud_git::worktree::{Worktree, worktrees};

use crate::repos::{Action, Refresh, Repo, Repos};
use crate::watcher::{Watch, WatchError, WatchEvent, WatchOptions, watch};

const LOG_COMMIT_COUNT: usize = 1200;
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

struct LogsAndBranches {
    logs: Vec<Commit>,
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
        logs: Option<Vec<Commit>>,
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
        }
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

    fn next_generation(&mut self, repo_id: &Path, query: Query) -> u64 {
        self.last_generation += 1;
        self.generations
            .insert((repo_id.to_path_buf(), query), self.last_generation);
        self.last_generation
    }

    // The result is saved into the repository the load started for: the user may switch tabs before git answers.
    fn spawn_load(
        &mut self,
        repo: &Repo,
        query: Query,
        generation: u64,
        load: impl FnOnce(&Git) -> gitgud_git::Result<Update> + Send + 'static,
    ) {
        let repo_id = repo.id.clone();
        let git = repo.git();
        let sender = self.sender.clone();
        let request_repaint = self.request_repaint.clone();
        self.loads_running += 1;
        std::thread::spawn(move || {
            let update = load(&git);
            let _ = sender.send(Message::Loaded {
                repo_id,
                query,
                generation,
                update,
            });
            request_repaint();
        });
    }

    fn load_status(&mut self, repo: &Repo) {
        let generation = self.next_generation(&repo.id, Query::Status);
        self.spawn_load(repo, Query::Status, generation, |git| {
            Ok(Update::Status {
                work_dir_status: status(git)?,
                operation_in_progress: operation_in_progress(git)?,
            })
        });
    }

    /// The log includes the remote tags already known; remote tags are read afterwards, without holding the refresh
    /// on the network.
    fn load_logs_and_branches(&mut self, repo: &Repo) {
        let generation = self.next_generation(&repo.id, Query::LogsAndBranches);
        self.log_loaded_at
            .insert(repo.id.clone(), SystemTime::now());
        let remote_tags_in_log = repo.data().remote_tags.clone();
        self.spawn_load(repo, Query::LogsAndBranches, generation, move |git| {
            load_logs_and_branches(git, remote_tags_in_log)
                .map(|loaded| Update::LogsAndBranches(Box::new(loaded)))
        });
    }

    fn load_remote_tags(
        &mut self,
        repo: &Repo,
        generation: u64,
        stash_shas: Vec<String>,
        remote_tags_in_log: Vec<Tag>,
    ) {
        let Some(remote_name) = tag_remote_name(&repo.data().remotes) else {
            return;
        };
        self.spawn_load(repo, Query::LogsAndBranches, generation, move |git| {
            // No network, or the remote is gone.
            let remote_tags = remote_tags(git, &remote_name).unwrap_or_default();
            let shas_in_log: HashSet<&str> = remote_tags_in_log
                .iter()
                .map(|tag| tag.sha.as_str())
                .collect();
            let logs = if remote_tags
                .iter()
                .all(|tag| shas_in_log.contains(tag.sha.as_str()))
            {
                None
            } else {
                Some(load_log(git, &stash_shas, &remote_tags)?)
            };
            Ok(Update::RemoteTags { remote_tags, logs })
        });
    }

    fn save(
        &mut self,
        repos: &mut Repos,
        repo_id: &Path,
        generation: u64,
        update: gitgud_git::Result<Update>,
    ) {
        let update = match update {
            Ok(update) => update,
            Err(error) => {
                self.notices.push(Notice::GitFailed(error.to_string()));
                return;
            }
        };
        let Some(repo) = repos.repo_mut(repo_id) else {
            return;
        };
        match update {
            Update::Status {
                work_dir_status,
                operation_in_progress,
            } => {
                let data = repo.data();
                if data.work_dir_status != work_dir_status
                    || data.operation_in_progress != operation_in_progress
                {
                    repo.update_data(|data| {
                        data.work_dir_status = work_dir_status;
                        data.operation_in_progress = operation_in_progress;
                    });
                }
            }
            Update::LogsAndBranches(loaded) => {
                let stash_shas = loaded
                    .stashes
                    .iter()
                    .map(|stash| stash.sha.clone())
                    .collect();
                let remote_tags_in_log = loaded.remote_tags_in_log.clone();
                save_logs_and_branches(repo, *loaded);
                self.load_remote_tags(repo, generation, stash_shas, remote_tags_in_log);
            }
            Update::RemoteTags { remote_tags, logs } => {
                let logs_changed = logs.as_ref().is_some_and(|logs| *logs != repo.data().logs);
                if remote_tags != repo.data().remote_tags || logs_changed {
                    repo.update_data(|data| {
                        data.remote_tags = remote_tags;
                        if let Some(logs) = logs {
                            data.logs = logs;
                        }
                    });
                }
            }
        }
    }

    fn watched_at(&mut self, generation: u64) -> Option<&mut WatchedWorktree> {
        self.watched
            .as_mut()
            .filter(|watched| watched.generation == generation)
    }

    fn on_worktree_change(&mut self, repos: &mut Repos, change: WorktreeChange) {
        let Some(repo) = repos.current() else { return };
        let refresh = match change {
            // The worktree folder deleted (or moved): refreshing all closes its tab, or leaves the removed linked worktree.
            WorktreeChange::Files if !repo.cwd().exists() => Refresh::All,
            WorktreeChange::Files => Refresh::Status,
            WorktreeChange::GitState(paths) => {
                let log_loaded_at = self
                    .log_loaded_at
                    .get(&repo.id)
                    .copied()
                    .unwrap_or(SystemTime::UNIX_EPOCH);
                let (index_paths, other_paths): (Vec<String>, Vec<String>) =
                    paths.into_iter().partition(|path| is_index(path));
                if changed_since(&other_paths, log_loaded_at) {
                    Refresh::All
                } else if !index_paths.is_empty() {
                    Refresh::Status
                } else {
                    return;
                }
            }
        };
        self.refresh(repos, refresh);
    }

    /// Watches the selected worktree, stopping the watch of the one selected before.
    fn watch_selected_worktree(&mut self, repos: &Repos) {
        let cwd = repos.current().map(|repo| repo.cwd().to_path_buf());
        if self.watched.as_ref().map(|watched| &watched.cwd) == cwd.as_ref() {
            return;
        }
        self.watched = None;
        let Some(cwd) = cwd else { return };

        self.last_generation += 1;
        let generation = self.last_generation;
        self.watched = Some(WatchedWorktree {
            cwd: cwd.clone(),
            generation,
            watches: Vec::new(),
            error_shown: false,
        });
        // A folder removed from the disk isn't watched: refreshing closes its tab, or leaves the removed worktree.
        if !cwd.exists() {
            return;
        }
        // Walking a large worktree takes a while.
        let sender = self.sender.clone();
        let request_repaint = self.request_repaint.clone();
        std::thread::spawn(move || start_watches(&cwd, generation, &sender, request_repaint));
    }
}

/// Watches the worktree's files, then git's state once its git dirs are known.
fn start_watches(
    cwd: &Path,
    generation: u64,
    sender: &Sender<Message>,
    request_repaint: Arc<dyn Fn() + Send + Sync>,
) {
    let send = {
        let sender = sender.clone();
        move |message: Message| {
            let _ = sender.send(message);
            request_repaint();
        }
    };
    let on_event = |to_change: fn(Vec<String>) -> WorktreeChange| {
        let send = send.clone();
        move |event: WatchEvent| match event {
            WatchEvent::Changed(paths) => send(Message::Changed {
                generation,
                change: to_change(paths),
            }),
            WatchEvent::Failed(error) => send(Message::WatchFailed { generation, error }),
        }
    };
    let on_watch = |result: Result<Watch, WatchError>| match result {
        Ok(watch) => send(Message::WatchStarted { generation, watch }),
        Err(error) => send(Message::WatchFailed { generation, error }),
    };

    let working_tree_options = WatchOptions {
        ignored_dirs: WORKING_TREE_IGNORED_DIRS.map(String::from).to_vec(),
        respect_git_ignore: true,
    };
    on_watch(watch(
        cwd,
        &working_tree_options,
        on_event(|_| WorktreeChange::Files),
    ));

    // The common dir holds the refs and each linked worktree's git dir (worktrees/<name>).
    let Ok(git_dirs) = Git::new(cwd).git_dirs() else {
        return;
    };
    let git_state_options = WatchOptions {
        ignored_dirs: COMMON_DIR_IGNORED_DIRS.map(String::from).to_vec(),
        respect_git_ignore: false,
    };
    // Lock files left out: they are renamed to the file they lock, which is seen too.
    let to_git_state_change = |paths: Vec<String>| {
        WorktreeChange::GitState(
            paths
                .into_iter()
                .filter(|path| !path.ends_with(".lock"))
                .collect(),
        )
    };
    on_watch(watch(
        &git_dirs.common_dir,
        &git_state_options,
        on_event(to_git_state_change),
    ));
}

/// Stashes first: the log includes their commits, then leaves them out.
fn load_logs_and_branches(
    git: &Git,
    remote_tags_in_log: Vec<Tag>,
) -> gitgud_git::Result<LogsAndBranches> {
    let stashes = stashes(git)?;
    let stash_shas: Vec<String> = stashes.iter().map(|stash| stash.sha.clone()).collect();
    std::thread::scope(|scope| {
        let logs = scope.spawn(|| load_log(git, &stash_shas, &remote_tags_in_log));
        let branches = scope.spawn(|| branches(git));
        let detached_head_sha = scope.spawn(|| detached_head_sha(git));
        let tags = scope.spawn(|| tags(git));
        let worktrees = scope.spawn(|| worktrees(git));
        let remotes = remotes(git)?;
        Ok(LogsAndBranches {
            logs: joined(logs)?,
            branches: joined(branches)?,
            detached_head_sha: joined(detached_head_sha)?,
            tags: joined(tags)?,
            worktrees: joined(worktrees)?,
            remotes,
            stashes,
            remote_tags_in_log: remote_tags_in_log.clone(),
        })
    })
}

fn joined<T>(
    handle: std::thread::ScopedJoinHandle<'_, gitgud_git::Result<T>>,
) -> gitgud_git::Result<T> {
    handle
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

/// The commits of every branch, remote branch and tag, the stashes and `remote_tags` (fetched tags have no local ref).
fn load_log(
    git: &Git,
    stash_shas: &[String],
    remote_tags: &[Tag],
) -> gitgud_git::Result<Vec<Commit>> {
    let mut extra_args = vec![
        "--remotes",
        "--tags",
        "--source",
        "--date-order",
        "--ignore-missing",
    ];
    extra_args.extend(stash_shas.iter().map(String::as_str));
    extra_args.extend(remote_tags.iter().map(|tag| tag.sha.as_str()));
    let logs = log(
        git,
        Some("--branches"),
        Some(LOG_COMMIT_COUNT),
        None,
        &extra_args,
    )?;
    // A stash shows as its index commit, not as itself.
    Ok(logs
        .into_iter()
        .filter(|commit| !stash_shas.contains(&commit.sha))
        .collect())
}

fn save_logs_and_branches(repo: &mut Repo, loaded: LogsAndBranches) {
    let data = repo.data();
    let changed = data.logs != loaded.logs
        || data.branches != loaded.branches
        || data.detached_head_sha != loaded.detached_head_sha
        || data.stashes != loaded.stashes
        || data.tags != loaded.tags
        || data.worktrees != loaded.worktrees
        || data.remotes != loaded.remotes;
    if !changed {
        return;
    }
    repo.update_data(|data| {
        data.logs = loaded.logs;
        data.branches = loaded.branches;
        data.detached_head_sha = loaded.detached_head_sha;
        data.stashes = loaded.stashes;
        data.tags = loaded.tags;
        data.worktrees = loaded.worktrees;
        data.remotes = loaded.remotes;
    });
}

/// The remote whose tags are shown: origin, else the first one.
fn tag_remote_name(remotes: &[Remote]) -> Option<String> {
    remotes
        .iter()
        .find(|remote| remote.name == "origin")
        .or(remotes.first())
        .map(|remote| remote.name.clone())
}

/// A worktree's index: staging rewrites it, which only changes the status.
fn is_index(path: &str) -> bool {
    path.ends_with("/index") && !path.contains("/refs/")
}

/// Whether a path was written after `time`, or deleted (a branch removed).
fn changed_since(paths: &[String], time: SystemTime) -> bool {
    paths.iter().any(|path| {
        std::fs::metadata(path)
            .and_then(|metadata| metadata.modified())
            .map_or(true, |modified| modified > time)
    })
}

#[cfg(test)]
mod tests;
