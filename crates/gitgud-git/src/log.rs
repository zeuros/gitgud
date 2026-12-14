//! Reads commits from `git log` and walks the loaded log.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet, VecDeque};

use crate::commit::{Commit, CommitIdentity, parse_unfolded_trailers, short};
use crate::{Git, Result};

/// One commit's fields, separated by NUL: sha, short sha, summary, body, refs, source,
/// author, committer, parents, trailers. Dates must be raw (`--date=raw`).
pub const LOG_FORMAT: &str = "--format=%H%x00%h%x00%s%x00%b%x00%D%x00%S%x00%an <%ae> %ad%x00%cn <%ce> %cd%x00%P%x00%(trailers:unfold,only)";
const LOG_FIELD_COUNT: usize = 10;

/// What `read_commits` appends to a command listing commits.
pub const LOG_FORMAT_ARGS: [&str; 6] = [
    "--date=raw",
    "-z",
    LOG_FORMAT,
    "--no-show-signature",
    "--no-color",
    "--",
];

/// Commits of `revision_range` (or every ref given in `extra_args`) and HEAD, newest first.
pub fn log(
    git: &Git,
    revision_range: Option<&str>,
    max_count: Option<usize>,
    skip: Option<usize>,
    extra_args: &[&str],
) -> Result<Vec<Commit>> {
    let max_count_arg = max_count.map(|count| format!("--max-count={count}"));
    let skip_arg = skip.map(|count| format!("--skip={count}"));
    let mut args = vec!["log"];
    args.extend(revision_range);
    args.extend(max_count_arg.as_deref());
    args.extend(skip_arg.as_deref());
    args.extend(extra_args);
    args.push("HEAD");
    read_commits(git, &args)
}

/// Runs a git command listing commits (`log`, `stash list`…) and parses them.
pub fn read_commits(git: &Git, args: &[&str]) -> Result<Vec<Commit>> {
    let mut all_args = args.to_vec();
    all_args.extend(LOG_FORMAT_ARGS);
    Ok(parse_log(&git.run(&all_args)?))
}

/// Parses `git log -z` in `LOG_FORMAT`, skipping commits whose identity doesn't parse.
pub fn parse_log(output: &str) -> Vec<Commit> {
    let mut fields: Vec<&str> = output.split('\0').collect();
    // -z ends the last record with a NUL; empty fields in between are kept.
    if fields.last() == Some(&"") {
        fields.pop();
    }
    let (records, _) = fields.as_chunks::<LOG_FIELD_COUNT>();
    records.iter().filter_map(parse_commit).collect()
}

fn parse_commit(fields: &[&str; LOG_FIELD_COUNT]) -> Option<Commit> {
    let &[
        sha,
        short_sha,
        summary,
        body,
        branches,
        source,
        author,
        committer,
        parents,
        trailers,
    ] = fields;
    // Tag names may hold commas: split refs on ", " and keep the `tag: ` ones.
    let tags = branches
        .split(", ")
        .filter_map(|name| name.strip_prefix("tag: "))
        .map(String::from)
        .collect();
    Some(Commit {
        sha: sha.into(),
        short_sha: short(short_sha).into(),
        summary: summary.into(),
        body: body.into(),
        branches: branches.into(),
        source: source.into(),
        author: CommitIdentity::parse(author)?,
        committer: CommitIdentity::parse(committer)?,
        parent_shas: parents.split_whitespace().map(String::from).collect(),
        // %(trailers:unfold) separates tokens and values with ": ".
        trailers: parse_unfolded_trailers(trailers, ":"),
        tags,
    })
}

/// The commits' indexes by SHA, to walk parents in the loaded log.
pub fn index_by_sha(log: &[Commit]) -> HashMap<String, usize> {
    log.iter()
        .enumerate()
        .map(|(index, commit)| (commit.sha.clone(), index))
        .collect()
}

/// The loaded log with its index by SHA, borrowed from the repository's projection or built for one walk.
#[derive(Clone)]
pub struct IndexedLog<'a> {
    pub commits: &'a [Commit],
    pub index_by_sha: Cow<'a, HashMap<String, usize>>,
}

impl<'a> IndexedLog<'a> {
    pub fn new(commits: &'a [Commit]) -> Self {
        let index_by_sha = Cow::Owned(index_by_sha(commits));
        Self {
            commits,
            index_by_sha,
        }
    }

    pub fn with_index(commits: &'a [Commit], index_by_sha: &'a HashMap<String, usize>) -> Self {
        Self {
            commits,
            index_by_sha: Cow::Borrowed(index_by_sha),
        }
    }

    fn index_of(&self, sha: &str) -> Option<usize> {
        self.index_by_sha.get(sha).copied()
    }

    fn parent_indexes(&self, index: usize) -> impl Iterator<Item = usize> + '_ {
        let parent_shas = &self.commits[index].parent_shas;
        parent_shas.iter().filter_map(|sha| self.index_of(sha))
    }
}

/// Whether `ancestor_sha` is reachable from `descendant_sha` within the loaded log; false for the same SHA.
pub fn is_ancestor(ancestor_sha: &str, descendant_sha: &str, log: &IndexedLog) -> bool {
    let (Some(ancestor), Some(descendant)) =
        (log.index_of(ancestor_sha), log.index_of(descendant_sha))
    else {
        return false;
    };
    if ancestor == descendant {
        return false;
    }
    let mut visited = vec![false; log.commits.len()];
    let mut queue = VecDeque::from([descendant]);
    while let Some(index) = queue.pop_front() {
        if index == ancestor {
            return true;
        }
        // The log lists children before parents, so rows past the ancestor's can't reach it.
        if index > ancestor || std::mem::replace(&mut visited[index], true) {
            continue;
        }
        queue.extend(log.parent_indexes(index));
    }
    false
}

/// Commits reachable from `sha` but not from `except_sha` within the loaded log, as `git rev-list --count except..sha`.
pub fn count_commits_not_in(sha: &str, except_sha: &str, log: &IndexedLog) -> usize {
    let excluded = reachable_rows(except_sha, log);
    let reachable = reachable_rows(sha, log);
    reachable
        .iter()
        .zip(&excluded)
        .filter(|&(&is_reachable, &is_excluded)| is_reachable && !is_excluded)
        .count()
}

// Breadth-first walk of the parents from `sha`, within the loaded log: which rows it reaches.
fn reachable_rows(sha: &str, log: &IndexedLog) -> Vec<bool> {
    let mut visited = vec![false; log.commits.len()];
    let mut queue: VecDeque<usize> = log.index_of(sha).into_iter().collect();
    while let Some(index) = queue.pop_front() {
        if !std::mem::replace(&mut visited[index], true) {
            queue.extend(log.parent_indexes(index));
        }
    }
    visited
}

/// `1 commit`, `3 commits`.
pub fn commit_count(count: usize) -> String {
    if count == 1 {
        "1 commit".into()
    } else {
        format!("{count} commits")
    }
}

/// The selection once the log changed, keeping the user's place when selected commits vanish:
/// a dropped commit gives its parent, a deleted branch its start commit, a rewritten commit its
/// new version. Outside the loaded log, the commit now on the same row; with nothing selected, the top row.
pub fn follow_selection(
    selected_shas: &[String],
    previous_log: &[Commit],
    log: &[Commit],
) -> Vec<String> {
    if log.is_empty() {
        return selected_shas.to_vec();
    }
    let shown_shas: HashSet<&str> = log.iter().map(|commit| commit.sha.as_str()).collect();
    if !selected_shas.is_empty()
        && selected_shas
            .iter()
            .all(|sha| shown_shas.contains(sha.as_str()))
    {
        return selected_shas.to_vec();
    }

    let previous_by_sha: HashMap<&str, &Commit> = previous_log
        .iter()
        .map(|commit| (commit.sha.as_str(), commit))
        .collect();
    let new_commits: Vec<&Commit> = log
        .iter()
        .filter(|commit| !previous_by_sha.contains_key(commit.sha.as_str()))
        .collect();
    let mut followed_shas: Vec<String> = Vec::new();
    for sha in selected_shas {
        let followed = if shown_shas.contains(sha.as_str()) {
            Some(sha.as_str())
        } else {
            replacement_of(sha, &previous_by_sha, &shown_shas, &new_commits)
        };
        if let Some(followed) = followed
            && !followed_shas.iter().any(|sha| sha == followed)
        {
            followed_shas.push(followed.to_string());
        }
    }
    if !followed_shas.is_empty() {
        return followed_shas;
    }

    let previous_row = previous_log
        .iter()
        .position(|commit| selected_shas.contains(&commit.sha))
        .unwrap_or(0);
    vec![log[previous_row.min(log.len() - 1)].sha.clone()]
}

// What stands for a vanished commit: its new version, else its nearest ancestor still shown (or that one's new version).
fn replacement_of<'a>(
    sha: &str,
    previous_by_sha: &HashMap<&str, &'a Commit>,
    shown_shas: &HashSet<&str>,
    new_commits: &[&'a Commit],
) -> Option<&'a str> {
    let mut commit = previous_by_sha.get(sha).copied();
    while let Some(current) = commit {
        if shown_shas.contains(current.sha.as_str()) {
            return Some(current.sha.as_str());
        }
        if let Some(rewritten) = rewritten_as(current, new_commits) {
            return Some(rewritten.sha.as_str());
        }
        commit = current
            .parent_shas
            .first()
            .and_then(|parent_sha| previous_by_sha.get(parent_sha.as_str()).copied());
    }
    None
}

// The commit that replaced `commit` after a reword, amend, rebase or squash: git keeps its author and author date.
fn rewritten_as<'a>(commit: &Commit, new_commits: &[&'a Commit]) -> Option<&'a Commit> {
    let candidates: Vec<&'a Commit> = new_commits
        .iter()
        .copied()
        .filter(|new_commit| {
            new_commit.author.email == commit.author.email
                && new_commit.author.date_seconds == commit.author.date_seconds
        })
        .collect();
    candidates
        .iter()
        .find(|candidate| candidate.summary == commit.summary)
        .or(candidates.first())
        .copied()
}

/// A commit found by [`grep_commits`].
#[derive(Clone, Debug, PartialEq)]
pub struct FoundCommit {
    pub sha: String,
    pub committer_date_seconds: i64,
}

/// Up to `max_count` commits of `log_args` and HEAD whose message or author holds `query`, ignoring case, newest
/// first. Two walks: git requires both when given `--grep` and `--author`.
pub fn grep_commits(
    git: &Git,
    query: &str,
    log_args: &[&str],
    max_count: usize,
) -> Result<Vec<FoundCommit>> {
    let max_count_arg = format!("--max-count={max_count}");
    let mut found = Vec::new();
    for filter in [format!("--grep={query}"), format!("--author={query}")] {
        let mut args = vec![
            "log",
            "-i",
            "--fixed-strings",
            filter.as_str(),
            max_count_arg.as_str(),
            "--format=%H %ct",
        ];
        args.extend(log_args);
        args.extend(["HEAD", "--"]);
        found.extend(git.run(&args)?.lines().filter_map(|line| {
            let (sha, date) = line.split_once(' ')?;
            Some(FoundCommit {
                sha: sha.to_string(),
                committer_date_seconds: date.parse().ok()?,
            })
        }));
    }
    found.sort_by(|a, b| {
        (b.committer_date_seconds, &b.sha).cmp(&(a.committer_date_seconds, &a.sha))
    });
    found.dedup_by(|a, b| a.sha == b.sha);
    found.truncate(max_count);
    Ok(found)
}

/// How many commits of `log_args` and HEAD were committed at `committer_date_seconds` or later: about as many as
/// `git log --date-order` lists down to a commit of that date.
pub fn count_commits_since(
    git: &Git,
    log_args: &[&str],
    committer_date_seconds: i64,
) -> Result<usize> {
    let since = format!("--since=@{committer_date_seconds}");
    let mut args = vec!["rev-list", "--count", since.as_str()];
    args.extend(log_args);
    args.extend(["HEAD", "--"]);
    Ok(git.run(&args)?.trim().parse().unwrap_or(0))
}

#[cfg(test)]
mod tests;
