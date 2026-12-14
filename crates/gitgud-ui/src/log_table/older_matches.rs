//! Search past the loaded log: git greps the messages and authors of every commit once the query settles, and the
//! log can be extended down to the oldest match found.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use gitgud_core::refresh::log_refs;
use gitgud_core::repos::Repo;
use gitgud_git::log::{FoundCommit, grep_commits};

/// Older matches looked for: enough to show they exist, without walking the whole history for a common word.
pub(super) const OLDER_MATCH_LIMIT: usize = 200;
/// How long the query stays unchanged before git searches: a walk of the whole history per keystroke is too much.
const SETTLE_DELAY: Duration = Duration::from_millis(400);

/// The repository, log revision and query searched.
type SearchKey = (PathBuf, u64, String);

#[derive(Default)]
pub(super) struct OlderMatches {
    /// The key typed last, and when.
    typed: Option<(SearchKey, Instant)>,
    searched_key: Option<SearchKey>,
    receiver: Option<Receiver<gitgud_git::Result<Vec<FoundCommit>>>>,
    /// The matches past the loaded log, newest first.
    pub(super) matches: Vec<FoundCommit>,
    /// The committer date the log is to be extended down to, once asked.
    pub(super) load_requested: Option<i64>,
}

impl OlderMatches {
    pub(super) fn is_searching(&self) -> bool {
        self.receiver.is_some()
    }
}

/// Starts git's search when `query` settled on a new key, and takes its result.
pub(super) fn update(
    ctx: &egui::Context,
    older: &mut OlderMatches,
    repo: &Repo,
    query: &str,
    loaded_match_count: usize,
) {
    if query.is_empty() {
        *older = OlderMatches::default();
        return;
    }
    let key = (repo.id.clone(), repo.log_revision(), query.to_string());
    if older.searched_key.as_ref() != Some(&key) {
        let typed_at = match &older.typed {
            Some((typed_key, typed_at)) if *typed_key == key => *typed_at,
            _ => {
                older.typed = Some((key.clone(), Instant::now()));
                older.matches.clear();
                older.receiver = None;
                Instant::now()
            }
        };
        let settled_in = SETTLE_DELAY.saturating_sub(typed_at.elapsed());
        if !settled_in.is_zero() {
            ctx.request_repaint_after(settled_in);
            return;
        }
        older.searched_key = Some(key);
        older.receiver = Some(spawn_search(ctx, repo, query, loaded_match_count));
    }

    let Some(result) = older
        .receiver
        .as_ref()
        .and_then(|receiver| receiver.try_recv().ok())
    else {
        return;
    };
    older.receiver = None;
    // A failed search shows no older matches: the loaded ones are still found.
    older.matches = older_than_loaded(result.unwrap_or_default(), |sha| {
        repo.log_index_of(sha).is_some()
    });
}

fn spawn_search(
    ctx: &egui::Context,
    repo: &Repo,
    query: &str,
    loaded_match_count: usize,
) -> Receiver<gitgud_git::Result<Vec<FoundCommit>>> {
    let (sender, receiver) = channel();
    let git = repo.git();
    let refs = log_refs(&repo.data().stashes, &repo.data().remote_tags);
    let query = query.to_string();
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let refs: Vec<&str> = refs.iter().map(String::as_str).collect();
        let max_count = loaded_match_count + OLDER_MATCH_LIMIT;
        let _ = sender.send(grep_commits(&git, &query, &refs, max_count));
        ctx.request_repaint();
    });
    receiver
}

/// The commits of `found` the log didn't load, newest first.
fn older_than_loaded(
    found: Vec<FoundCommit>,
    is_loaded: impl Fn(&str) -> bool,
) -> Vec<FoundCommit> {
    found
        .into_iter()
        .filter(|commit| !is_loaded(&commit.sha))
        .take(OLDER_MATCH_LIMIT)
        .collect()
}

/// "3 older matches", "200+ older matches" when the search stopped at the limit.
pub(super) fn older_matches_label(match_count: usize) -> String {
    let more = if match_count >= OLDER_MATCH_LIMIT {
        "+"
    } else {
        ""
    };
    let noun = if match_count == 1 { "match" } else { "matches" };
    format!("{match_count}{more} older {noun}")
}

#[cfg(test)]
mod tests;
