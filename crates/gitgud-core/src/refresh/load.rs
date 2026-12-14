//! Loading git data on worker threads and saving it into the repositories.

use super::*;
use crate::graph::layout_log_graphs;
use crate::log_search::search_texts;
use crate::repos::{RepoData, head_sha};

impl Refresher {
    pub(super) fn next_generation(&mut self, repo_id: &Path, query: Query) -> u64 {
        self.last_generation += 1;
        self.generations
            .insert((repo_id.to_path_buf(), query), self.last_generation);
        self.last_generation
    }

    // The result is saved into the repository the load started for: the user may switch tabs before git answers.
    pub(super) fn spawn_load(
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

    pub(super) fn load_status(&mut self, repo: &Repo) {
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
    pub(super) fn load_logs_and_branches(&mut self, repo: &Repo) {
        let generation = self.next_generation(&repo.id, Query::LogsAndBranches);
        self.log_loaded_at
            .insert(repo.id.clone(), SystemTime::now());
        let remote_tags_in_log = repo.data().remote_tags.clone();
        let log_commit_count = self.log_commit_count;
        self.spawn_load(repo, Query::LogsAndBranches, generation, move |git| {
            load_logs_and_branches(git, remote_tags_in_log, log_commit_count)
                .map(|loaded| Update::LogsAndBranches(Box::new(loaded)))
        });
    }

    pub(super) fn load_remote_tags(
        &mut self,
        repo: &Repo,
        generation: u64,
        stashes: Vec<Stash>,
        remote_tags_in_log: Vec<Tag>,
    ) {
        let Some(remote_name) = tag_remote_name(&repo.data().remotes) else {
            return;
        };
        let log_commit_count = self.log_commit_count;
        let head_sha = repo.head_sha().map(str::to_string);
        self.spawn_load(repo, Query::LogsAndBranches, generation, move |git| {
            // No network, or the remote is gone.
            let remote_tags = remote_tags(git, &remote_name).unwrap_or_default();
            let shas_in_log: HashSet<&str> = remote_tags_in_log
                .iter()
                .map(|tag| tag.sha.as_str())
                .collect();
            let log = if remote_tags
                .iter()
                .all(|tag| shas_in_log.contains(tag.sha.as_str()))
            {
                None
            } else {
                let commits = load_log(git, &stashes, &remote_tags, log_commit_count)?;
                Some(derive_log(commits, head_sha.as_deref()))
            };
            Ok(Update::RemoteTags { remote_tags, log })
        });
    }

    pub(super) fn save(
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
                let stashes = loaded.stashes.clone();
                let remote_tags_in_log = loaded.remote_tags_in_log.clone();
                save_logs_and_branches(repo, *loaded);
                self.load_remote_tags(repo, generation, stashes, remote_tags_in_log);
            }
            Update::RemoteTags { remote_tags, log } => {
                let logs_changed = log
                    .as_ref()
                    .is_some_and(|log| log.commits != repo.data().logs);
                if remote_tags != repo.data().remote_tags || logs_changed {
                    repo.update_data(|data| {
                        data.remote_tags = remote_tags;
                        if let Some(log) = log {
                            save_log(data, log);
                        }
                    });
                }
            }
        }
    }
}
/// Stashes first: the log includes their commits, then leaves them out.
pub(super) fn load_logs_and_branches(
    git: &Git,
    remote_tags_in_log: Vec<Tag>,
    log_commit_count: usize,
) -> gitgud_git::Result<LogsAndBranches> {
    let stashes = stashes(git)?;
    std::thread::scope(|scope| {
        let logs = scope.spawn(|| load_log(git, &stashes, &remote_tags_in_log, log_commit_count));
        let branches = scope.spawn(|| branches(git));
        let detached_head_sha = scope.spawn(|| detached_head_sha(git));
        let tags = scope.spawn(|| tags(git));
        let worktrees = scope.spawn(|| worktrees(git));
        let remotes = remotes(git)?;
        let branches = joined(branches)?;
        let detached_head_sha = joined(detached_head_sha)?;
        let head_sha = head_sha(&branches, detached_head_sha.as_deref());
        Ok(LogsAndBranches {
            log: derive_log(joined(logs)?, head_sha),
            branches,
            detached_head_sha,
            tags: joined(tags)?,
            worktrees: joined(worktrees)?,
            remotes,
            stashes: stashes.clone(),
            remote_tags_in_log: remote_tags_in_log.clone(),
        })
    })
}

/// The search texts and graphs of `commits`, checked out at `head_sha`.
fn derive_log(commits: Vec<Commit>, head_sha: Option<&str>) -> LoadedLog {
    LoadedLog {
        search_texts: search_texts(&commits),
        graphs: layout_log_graphs(&commits, head_sha),
        commits,
    }
}

fn save_log(data: &mut RepoData, log: LoadedLog) {
    data.logs = log.commits;
    data.log_search_texts = log.search_texts;
    data.log_graphs = log.graphs;
}

pub(super) fn joined<T>(
    handle: std::thread::ScopedJoinHandle<'_, gitgud_git::Result<T>>,
) -> gitgud_git::Result<T> {
    handle
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

/// The commits of every branch, remote branch and tag, the stashes and `remote_tags` (fetched tags have no local ref).
/// A stash shows as its index commit: the stash commit and its untracked files commit are left out.
pub(super) fn load_log(
    git: &Git,
    stashes: &[Stash],
    remote_tags: &[Tag],
    commit_count: usize,
) -> gitgud_git::Result<Vec<Commit>> {
    let mut extra_args = vec![
        "--remotes",
        "--tags",
        "--source",
        "--date-order",
        "--ignore-missing",
    ];
    extra_args.extend(stashes.iter().map(|stash| stash.sha.as_str()));
    extra_args.extend(remote_tags.iter().map(|tag| tag.sha.as_str()));
    let mut logs = log(
        git,
        Some("--branches"),
        Some(commit_count),
        None,
        &extra_args,
    )?;
    logs.extend(commits_missing_for_stashes(git, &logs, stashes)?);
    let hidden_shas: HashSet<&str> = stashes
        .iter()
        .flat_map(|stash| [Some(stash.sha.as_str()), stash.untracked_sha()])
        .flatten()
        .collect();
    Ok(logs
        .into_iter()
        .filter(|commit| !hidden_shas.contains(commit.sha.as_str()))
        .collect())
}

/// The base and index commits of the stashes older than the log's commit limit, so every stash shows.
fn commits_missing_for_stashes(
    git: &Git,
    logs: &[Commit],
    stashes: &[Stash],
) -> gitgud_git::Result<Vec<Commit>> {
    let mut missing_shas: Vec<&str> = Vec::new();
    for parent_sha in stashes
        .iter()
        .flat_map(|stash| stash.parent_shas.iter().take(2))
    {
        let known = logs.iter().any(|commit| &commit.sha == parent_sha);
        if !known && !missing_shas.contains(&parent_sha.as_str()) {
            missing_shas.push(parent_sha);
        }
    }
    if missing_shas.is_empty() {
        return Ok(Vec::new());
    }
    let mut args = vec!["log", "--no-walk=unsorted", "--source"];
    args.extend(missing_shas);
    read_commits(git, &args)
}

pub(super) fn save_logs_and_branches(repo: &mut Repo, loaded: LogsAndBranches) {
    let data = repo.data();
    let changed = data.logs != loaded.log.commits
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
        save_log(data, loaded.log);
        data.branches = loaded.branches;
        data.detached_head_sha = loaded.detached_head_sha;
        data.stashes = loaded.stashes;
        data.tags = loaded.tags;
        data.worktrees = loaded.worktrees;
        data.remotes = loaded.remotes;
    });
}

/// The remote whose tags are shown: origin, else the first one.
pub(super) fn tag_remote_name(remotes: &[Remote]) -> Option<String> {
    remotes
        .iter()
        .find(|remote| remote.name == "origin")
        .or(remotes.first())
        .map(|remote| remote.name.clone())
}
