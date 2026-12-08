//! Loading git data on worker threads and saving it into the repositories.

use super::*;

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
        self.spawn_load(repo, Query::LogsAndBranches, generation, move |git| {
            load_logs_and_branches(git, remote_tags_in_log)
                .map(|loaded| Update::LogsAndBranches(Box::new(loaded)))
        });
    }

    pub(super) fn load_remote_tags(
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
                Some(load_log(git, &stash_shas, &remote_tags, LOG_COMMIT_COUNT)?)
            };
            Ok(Update::RemoteTags { remote_tags, logs })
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
}
/// Stashes first: the log includes their commits, then leaves them out.
pub(super) fn load_logs_and_branches(
    git: &Git,
    remote_tags_in_log: Vec<Tag>,
) -> gitgud_git::Result<LogsAndBranches> {
    let stashes = stashes(git)?;
    let stash_shas: Vec<String> = stashes.iter().map(|stash| stash.sha.clone()).collect();
    std::thread::scope(|scope| {
        let logs =
            scope.spawn(|| load_log(git, &stash_shas, &remote_tags_in_log, LOG_COMMIT_COUNT));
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

pub(super) fn joined<T>(
    handle: std::thread::ScopedJoinHandle<'_, gitgud_git::Result<T>>,
) -> gitgud_git::Result<T> {
    handle
        .join()
        .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

/// The commits of every branch, remote branch and tag, the stashes and `remote_tags` (fetched tags have no local ref).
pub(super) fn load_log(
    git: &Git,
    stash_shas: &[String],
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
    extra_args.extend(stash_shas.iter().map(String::as_str));
    extra_args.extend(remote_tags.iter().map(|tag| tag.sha.as_str()));
    let logs = log(
        git,
        Some("--branches"),
        Some(commit_count),
        None,
        &extra_args,
    )?;
    let mut logs = logs;
    logs.extend(commits_missing_for_stashes(git, &logs, stash_shas)?);
    // A stash shows as its index commit, not as itself.
    Ok(logs
        .into_iter()
        .filter(|commit| !stash_shas.contains(&commit.sha))
        .collect())
}

/// The base and index commits of the stashes older than the log's commit limit, so every stash shows.
fn commits_missing_for_stashes(
    git: &Git,
    logs: &[Commit],
    stash_shas: &[String],
) -> gitgud_git::Result<Vec<Commit>> {
    if stash_shas.is_empty() {
        return Ok(Vec::new());
    }
    let mut args = vec!["log", "--no-walk=unsorted", "--source"];
    args.extend(stash_shas.iter().map(String::as_str));
    let stash_commits = read_commits(git, &args)?;
    let mut missing_shas: Vec<&str> = Vec::new();
    for parent_sha in stash_commits
        .iter()
        .flat_map(|commit| commit.parent_shas.iter().take(2))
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
pub(super) fn tag_remote_name(remotes: &[Remote]) -> Option<String> {
    remotes
        .iter()
        .find(|remote| remote.name == "origin")
        .or(remotes.first())
        .map(|remote| remote.name.clone())
}
