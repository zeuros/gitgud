//! Background fetch: when it is due, and the fetch itself, which never asks for a sign-in.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use gitgud_git::credential::authentication_failure;
use gitgud_git::{Git, Result};

/// What the caller shows after a background fetch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FetchResult {
    Fetched,
    /// The server wants a credential: a toast with a Sign in button, as the dialog waits for a fetch of the user's.
    NeedsSignIn {
        server_url: String,
    },
    Failed(String),
}

/// Fetches and prunes. Git doesn't prompt (`GIT_TERMINAL_PROMPT=0`), so a missing credential comes back as an error.
pub fn fetch(git: &Git) -> FetchResult {
    match git.run(&["fetch", "--prune"]) {
        Ok(_) => FetchResult::Fetched,
        Err(error) => {
            let message = error.to_string();
            match authentication_failure(&message) {
                Some(failure) => FetchResult::NeedsSignIn {
                    server_url: failure.server_url,
                },
                None => FetchResult::Failed(message),
            }
        }
    }
}

/// When the repository was last fetched (`FETCH_HEAD`'s modification time); none if it never was.
pub fn last_fetched_at(git: &Git) -> Result<Option<SystemTime>> {
    let path = git.git_path("FETCH_HEAD")?;
    Ok(std::fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok())
}

/// Time left before the next fetch; zero when overdue or when there was none yet.
pub fn time_until_next_fetch(
    last_fetched_at: Option<SystemTime>,
    now: SystemTime,
    interval: Duration,
) -> Duration {
    let Some(last_fetched_at) = last_fetched_at else {
        return Duration::ZERO;
    };
    let elapsed = now.duration_since(last_fetched_at).unwrap_or_default();
    interval.saturating_sub(elapsed)
}

/// Repositories already told that auto-fetch needs a sign-in, once per session.
#[derive(Default)]
pub struct SignInReminders {
    told: HashSet<PathBuf>,
}

impl SignInReminders {
    /// True the first time for a repository.
    pub fn should_tell(&mut self, cwd: &Path) -> bool {
        self.told.insert(cwd.to_path_buf())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const INTERVAL: Duration = Duration::from_secs(300);

    #[test]
    fn never_fetched_is_due_now() {
        assert_eq!(
            time_until_next_fetch(None, SystemTime::now(), INTERVAL),
            Duration::ZERO
        );
    }

    #[test]
    fn waits_for_the_rest_of_the_interval() {
        let now = SystemTime::now();
        let last = now - Duration::from_secs(100);
        assert_eq!(
            time_until_next_fetch(Some(last), now, INTERVAL),
            Duration::from_secs(200)
        );
    }

    #[test]
    fn overdue_is_due_now() {
        let now = SystemTime::now();
        let last = now - Duration::from_secs(900);
        assert_eq!(
            time_until_next_fetch(Some(last), now, INTERVAL),
            Duration::ZERO
        );
    }

    #[test]
    fn a_fetch_in_the_future_waits_a_whole_interval() {
        let now = SystemTime::now();
        let last = now + Duration::from_secs(60);
        assert_eq!(time_until_next_fetch(Some(last), now, INTERVAL), INTERVAL);
    }

    #[test]
    fn tells_each_repository_once() {
        let mut reminders = SignInReminders::default();
        assert!(reminders.should_tell(Path::new("/a")));
        assert!(!reminders.should_tell(Path::new("/a")));
        assert!(reminders.should_tell(Path::new("/b")));
    }
}
