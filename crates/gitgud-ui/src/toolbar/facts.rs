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
    pub head_counts: Option<AheadBehind>,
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
            let head = repo
                .head_branch()
                .and_then(|branch| Some((branch.ref_name.clone(), branch.upstream.clone()?)));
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

/// `head`: the checked out branch's ref name and upstream.
fn read_facts(git: &Git, head: Option<(String, String)>) -> Facts {
    Facts {
        undo: undo_state(git),
        head_counts: head.and_then(|(ref_name, upstream)| {
            ahead_behind(git, &ref_name, &format!("refs/remotes/{upstream}")).ok()
        }),
        last_fetched_at: last_fetched_at(git).ok().flatten(),
    }
}
