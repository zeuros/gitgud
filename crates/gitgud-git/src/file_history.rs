//! A file's history across renames, and its blame.

use std::collections::HashMap;

use crate::commit::FileStatus;
use crate::{Git, Result};

/// A commit that changed the file.
#[derive(Clone, Debug, PartialEq)]
pub struct FileHistoryEntry {
    pub sha: String,
    pub author: String,
    pub date_seconds: i64,
    pub summary: String,
    /// The file's path in that commit (it may have been renamed since).
    pub path: String,
    pub status: FileStatus,
}

/// A commit that last changed some lines.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlameCommit {
    pub sha: String,
    pub author: String,
    pub date_seconds: i64,
    pub summary: String,
    /// The file's path in that commit.
    pub path: String,
    /// False for lines not committed yet.
    pub committed: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BlameLine {
    pub sha: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Blame {
    pub lines: Vec<BlameLine>,
    pub commits: HashMap<String, BlameCommit>,
}

const FIELD_SEPARATOR: char = '\x1f';
const RECORD_SEPARATOR: char = '\x1e';
const FILE_HISTORY_FORMAT: &str = "--format=\x1e%H\x1f%an\x1f%at\x1f%s";

/// Commits that changed the file, newest first, following its renames, from `revision` back.
pub fn file_history(git: &Git, path: &str, revision: &str) -> Result<Vec<FileHistoryEntry>> {
    let output = git.run(&[
        "log",
        "--follow",
        "--name-status",
        FILE_HISTORY_FORMAT,
        revision,
        "--",
        path,
    ])?;
    Ok(parse_file_history(&output))
}

/// Who last changed each line of the file at `revision`, or in the working tree.
pub fn blame(git: &Git, path: &str, revision: Option<&str>) -> Result<Blame> {
    let mut args = vec!["blame", "--porcelain"];
    args.extend(revision);
    args.extend(["--", path]);
    Ok(parse_blame(&git.run(&args)?))
}

/// Parses `FILE_HISTORY_FORMAT` records: a header line per commit, then the file's name-status line.
pub fn parse_file_history(output: &str) -> Vec<FileHistoryEntry> {
    output
        .split(RECORD_SEPARATOR)
        .filter(|record| !record.trim().is_empty())
        .filter_map(parse_file_history_record)
        .collect()
}

fn parse_file_history_record(record: &str) -> Option<FileHistoryEntry> {
    let mut lines = record.split('\n');
    let header = lines.next()?;
    let name_status = lines.find(|line| !line.is_empty())?;
    let mut fields = header.split(FIELD_SEPARATOR);
    let (sha, author, date, summary) = (
        fields.next()?,
        fields.next()?,
        fields.next()?,
        fields.next().unwrap_or_default(),
    );
    let mut columns = name_status.split('\t');
    let letter = columns.next()?;
    let paths: Vec<&str> = columns.collect();
    let path = *paths.last()?;
    let old_path = paths[0].to_string();
    let status = match letter.chars().next() {
        Some('A') => FileStatus::New,
        Some('D') => FileStatus::Deleted,
        Some('R') => FileStatus::Renamed { old_path },
        Some('C') => FileStatus::Copied { old_path },
        _ => FileStatus::Modified,
    };
    Some(FileHistoryEntry {
        sha: sha.into(),
        author: author.into(),
        date_seconds: date.parse().ok()?,
        summary: summary.into(),
        path: path.into(),
        status,
    })
}

/// Parses `git blame --porcelain`: a `<sha> <original line> <line> [<count>]` header per line,
/// the commit's details the first time it shows up, then the line itself after a tab.
pub fn parse_blame(output: &str) -> Blame {
    let mut blame = Blame::default();
    let mut sha = String::new();

    for line in output.split('\n') {
        if let Some(text) = line.strip_prefix('\t') {
            blame.lines.push(BlameLine {
                sha: sha.clone(),
                text: text.into(),
            });
            continue;
        }

        if let Some(header_sha) = blame_header_sha(line) {
            sha = header_sha.into();
            blame
                .commits
                .entry(sha.clone())
                .or_insert_with(|| BlameCommit {
                    sha: sha.clone(),
                    committed: sha.bytes().any(|byte| byte != b'0'),
                    ..BlameCommit::default()
                });
            continue;
        }

        let Some(commit) = blame.commits.get_mut(&sha) else {
            continue;
        };
        let Some((key, value)) = line.split_once(' ') else {
            continue;
        };
        match key {
            "author" => commit.author = value.into(),
            "author-time" => commit.date_seconds = value.parse().unwrap_or_default(),
            "summary" => commit.summary = value.into(),
            "filename" => commit.path = value.into(),
            _ => {}
        }
    }

    blame
}

// The SHA of a `<40 hex sha> <number> <number>` header line.
fn blame_header_sha(line: &str) -> Option<&str> {
    let mut words = line.split(' ');
    let sha = words.next()?;
    let is_sha = sha.len() == 40
        && sha
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
    let is_number = |word: Option<&str>| {
        word.is_some_and(|word| !word.is_empty() && word.bytes().all(|byte| byte.is_ascii_digit()))
    };
    (is_sha && is_number(words.next()) && is_number(words.next())).then_some(sha)
}

/// Whether line `index` starts a block of lines from the same commit.
pub fn starts_blame_block(blame: &Blame, index: usize) -> bool {
    index == 0 || blame.lines[index - 1].sha != blame.lines[index].sha
}

#[cfg(test)]
mod tests;
