//! What the buttons need beyond the repository's data, read by git on a worker thread whenever that data changes.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::SystemTime;

use gitgud_core::ahead_behind::{AheadBehind, ahead_behind};
use gitgud_core::auto_fetch::last_fetched_at;
use gitgud_core::repos::Repo;
use gitgud_core::undo::{UndoState, undo_state};
use gitgud_git::Git;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    pub undo: UndoState,
    /// The checked out branch against its upstream; `None` without one, or when the upstream is gone.
    pub pull_counts: Option<AheadBehind>,
    /// The checked out branch against its push target; `None` without one, or before its first push.
    pub push_counts: Option<AheadBehind>,
    pub last_fetched_at: Option<SystemTime>,
}

/// The data the facts were read from: the worktree and its revision.
#[derive(Clone, Debug, PartialEq, Eq)]
struct FactsKey {
    cwd: PathBuf,
    revision: u64,
}

/// Reads the facts again when the repository's data changes, one read at a time.
#[derive(Default)]
pub struct FactsLoader {
    facts: Facts,
    loaded_key: Option<FactsKey>,
    loading: Option<(FactsKey, Receiver<Facts>)>,
}

impl FactsLoader {
    /// The latest facts of `repo`, starting a read when they're outdated.
    pub fn update(&mut self, ctx: &egui::Context, repo: &Repo) -> &Facts {
        if let Some((key, receiver)) = &self.loading {
            match receiver.try_recv() {
                Ok(facts) => {
                    self.facts = facts;
                    self.loaded_key = Some(key.clone());
                    self.loading = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.loaded_key = Some(key.clone());
                    self.loading = None;
                }
                Err(TryRecvError::Empty) => {}
            }
        }

        let key = FactsKey {
            cwd: repo.cwd().to_path_buf(),
            revision: repo.revision(),
        };
        if self.loading.is_none() && self.loaded_key.as_ref() != Some(&key) {
            // Another repository's facts would mislead until the read ends.
            if self
                .loaded_key
                .as_ref()
                .is_some_and(|loaded| loaded.cwd != key.cwd)
            {
                self.facts = Facts::default();
            }
            let head = repo.head_branch().map(|branch| HeadRefs {
                ref_name: branch.ref_name.clone(),
                upstream: branch.upstream.clone(),
                push_target: branch.push_target.clone(),
            });
            let git = repo.git();
            let repaint_ctx = ctx.clone();
            let (sender, receiver) = channel();
            std::thread::spawn(move || {
                let _ = sender.send(read_facts(&git, head));
                repaint_ctx.request_repaint();
            });
            self.loading = Some((key, receiver));
        }
        &self.facts
    }
}

/// The checked out branch and the remote branches it pulls from and pushes to.
struct HeadRefs {
    ref_name: String,
    upstream: Option<String>,
    push_target: Option<String>,
}

fn read_facts(git: &Git, head: Option<HeadRefs>) -> Facts {
    let counts_against = |head: &HeadRefs, remote_branch: Option<&String>| {
        let remote_ref = format!("refs/remotes/{}", remote_branch?);
        ahead_behind(git, &head.ref_name, &remote_ref).ok()
    };
    let (pull_counts, push_counts) = match &head {
        Some(head) => {
            let pull_counts = counts_against(head, head.upstream.as_ref());
            let push_counts = if head.push_target == head.upstream {
                pull_counts
            } else {
                counts_against(head, head.push_target.as_ref())
            };
            (pull_counts, push_counts)
        }
        None => (None, None),
    };
    Facts {
        undo: undo_state(git),
        pull_counts,
        push_counts,
        last_fetched_at: last_fetched_at(git).ok().flatten(),
    }
}
