//! Watching the selected worktree, and what its changes refresh.

use super::*;

impl Refresher {
    pub(super) fn watched_at(&mut self, generation: u64) -> Option<&mut WatchedWorktree> {
        self.watched
            .as_mut()
            .filter(|watched| watched.generation == generation)
    }

    pub(super) fn on_worktree_change(&mut self, repos: &mut Repos, change: WorktreeChange) {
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
    pub(super) fn watch_selected_worktree(&mut self, repos: &Repos) {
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
pub(super) fn start_watches(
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

/// A worktree's index: staging rewrites it, which only changes the status.
pub(super) fn is_index(path: &str) -> bool {
    path.ends_with("/index") && !path.contains("/refs/")
}

/// Whether a path was written after `time`, or deleted (a branch removed).
pub(super) fn changed_since(paths: &[String], time: SystemTime) -> bool {
    paths.iter().any(|path| {
        std::fs::metadata(path)
            .and_then(|metadata| metadata.modified())
            .map_or(true, |modified| modified > time)
    })
}
