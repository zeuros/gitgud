//! Fetches the current repository in the background when its auto-fetch interval has passed.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant, SystemTime};

use gitgud_core::auto_fetch::{
    FetchResult, SignInReminders, fetch, last_fetched_at, time_until_next_fetch,
};
use gitgud_core::repos::Repo;

use crate::toasts::Toast;

/// What a check found: the fetch's result when one was due, and the time left before the next.
struct Checked {
    fetch_result: Option<FetchResult>,
    time_until_next: Duration,
}

/// Checks one repository at a time, off the UI thread.
#[derive(Default)]
pub struct AutoFetcher {
    checking: Option<(PathBuf, Receiver<Checked>)>,
    /// The repository checked last, and when to check it again.
    next_check: Option<(PathBuf, Instant)>,
    /// Repositories already told that a fetch failed or needs a sign-in, once per session.
    told: SignInReminders,
}

/// Reads `FETCH_HEAD`'s time and fetches when due.
fn check(repo: &Repo, interval: Duration) -> Receiver<Checked> {
    let git = repo.git();
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let last = last_fetched_at(&git).ok().flatten();
        let checked = if time_until_next_fetch(last, SystemTime::now(), interval).is_zero() {
            Checked {
                fetch_result: Some(fetch(&git)),
                time_until_next: interval,
            }
        } else {
            Checked {
                fetch_result: None,
                time_until_next: time_until_next_fetch(last, SystemTime::now(), interval),
            }
        };
        let _ = sender.send(checked);
    });
    receiver
}

impl AutoFetcher {
    /// Starts a check when one is due; returns whether a fetch ended, and a toast to show.
    pub fn update(
        &mut self,
        ctx: &egui::Context,
        repo: Option<&Repo>,
        interval: Duration,
    ) -> (bool, Option<Toast>) {
        let mut fetched = false;
        let mut toast = None;
        if let Some((cwd, receiver)) = &self.checking {
            match receiver.try_recv() {
                Err(TryRecvError::Empty) => return (false, None),
                Err(TryRecvError::Disconnected) => {
                    self.next_check = Some((cwd.clone(), Instant::now() + interval));
                }
                Ok(checked) => {
                    self.next_check = Some((cwd.clone(), Instant::now() + checked.time_until_next));
                    match checked.fetch_result {
                        None => {}
                        Some(FetchResult::Fetched) => fetched = true,
                        Some(FetchResult::NeedsSignIn { server_url }) => {
                            toast = self.told.should_tell(cwd).then(|| {
                                Toast::warning("Auto-fetch needs a sign-in").with_detail(format!(
                                    "{server_url} wants a credential: fetch once from the toolbar to sign in."
                                ))
                            });
                        }
                        Some(FetchResult::Failed(error)) => {
                            toast = self
                                .told
                                .should_tell(cwd)
                                .then(|| Toast::warning("Auto-fetch failed").with_detail(error));
                        }
                    }
                }
            }
            self.checking = None;
        }

        let Some(repo) = repo else {
            return (fetched, toast);
        };
        let now = Instant::now();
        let due = match &self.next_check {
            Some((cwd, at)) if cwd.as_path() == repo.cwd() => *at <= now,
            _ => true,
        };
        if due {
            self.checking = Some((repo.cwd().to_path_buf(), check(repo, interval)));
        } else if let Some((_, at)) = &self.next_check {
            ctx.request_repaint_after(*at - now);
        }
        (fetched, toast)
    }
}
