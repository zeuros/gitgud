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
mod tests {
    use super::*;
    use crate::commit::test_repo::TestRepo;

    #[test]
    fn reads_commits_with_the_path_the_file_had_in_each_of_them() {
        let output = "\x1eccc\x1fAda\x1f1767430800\x1fEdit\n\nM\tnew.txt\n\
                      \x1ebbb\x1fBob\x1f1767344400\x1fRename\n\nR100\told.txt\tnew.txt\n\
                      \x1eaaa\x1fBob\x1f1767258000\x1fAdd\n\nA\told.txt\n";

        let history = parse_file_history(output);

        let summaries: Vec<(&str, &str, &str)> = history
            .iter()
            .map(|entry| {
                (
                    entry.sha.as_str(),
                    entry.summary.as_str(),
                    entry.path.as_str(),
                )
            })
            .collect();
        assert_eq!(
            summaries,
            vec![
                ("ccc", "Edit", "new.txt"),
                ("bbb", "Rename", "new.txt"),
                ("aaa", "Add", "old.txt")
            ]
        );
        assert_eq!(
            history[1].status,
            FileStatus::Renamed {
                old_path: "old.txt".into()
            }
        );
        assert_eq!(history[2].status, FileStatus::New);
        assert_eq!(history[0].author, "Ada");
        assert_eq!(history[0].date_seconds, 1767430800);
    }

    #[test]
    fn returns_nothing_for_an_empty_log() {
        assert!(parse_file_history("").is_empty());
    }

    fn blame_output() -> String {
        let a = "a".repeat(40);
        let b = "b".repeat(40);
        let not_committed = "0".repeat(40);
        [
            format!("{a} 1 1 2"),
            "author Ada".into(),
            "author-mail <ada@x>".into(),
            "author-time 1767225600".into(),
            "author-tz +0000".into(),
            "summary First".into(),
            "filename old.txt".into(),
            "\tline one".into(),
            format!("{a} 2 2"),
            "\t\tindented".into(),
            format!("{b} 3 3 1"),
            "author Bob".into(),
            "author-time 1767312000".into(),
            "summary Second".into(),
            format!("previous {a} old.txt"),
            "filename new.txt".into(),
            "\tline three".into(),
            format!("{not_committed} 4 4 1"),
            "author Not Committed Yet".into(),
            "author-time 1767312000".into(),
            "summary Version of new.txt".into(),
            "filename new.txt".into(),
            "\tauthor of nothing".into(),
            String::new(),
        ]
        .join("\n")
    }

    #[test]
    fn attributes_each_line_to_its_commit() {
        let blame = parse_blame(&blame_output());

        let lines: Vec<(char, &str)> = blame
            .lines
            .iter()
            .map(|line| (line.sha.chars().next().unwrap(), line.text.as_str()))
            .collect();
        assert_eq!(
            lines,
            vec![
                ('a', "line one"),
                ('a', "\tindented"),
                ('b', "line three"),
                ('0', "author of nothing")
            ]
        );
        let a = &blame.commits[&"a".repeat(40)];
        assert_eq!(
            (
                a.author.as_str(),
                a.summary.as_str(),
                a.path.as_str(),
                a.committed
            ),
            ("Ada", "First", "old.txt", true)
        );
        let b = &blame.commits[&"b".repeat(40)];
        assert_eq!(
            (b.author.as_str(), b.summary.as_str(), b.path.as_str()),
            ("Bob", "Second", "new.txt")
        );
        assert_eq!(b.date_seconds, 1767312000);
        assert!(!blame.commits[&"0".repeat(40)].committed);
    }

    #[test]
    fn finds_where_blocks_start() {
        let blame = parse_blame(&blame_output());
        let starts: Vec<bool> = (0..blame.lines.len())
            .map(|index| starts_blame_block(&blame, index))
            .collect();
        assert_eq!(starts, vec![true, false, true, true]);
    }

    #[test]
    fn follows_a_file_across_a_rename_and_blames_it() {
        let repo = TestRepo::new();
        repo.write("old.txt", "one\ntwo\nthree\nfour\n");
        let add_sha = repo.commit("Add", "1700000000 +0000");
        repo.run_as_ada(&["mv", "old.txt", "new.txt"]);
        let rename_sha = repo.commit("Rename", "1700000100 +0000");
        repo.write("new.txt", "one\ntwo\nthree\nfour\nfive\n");
        let edit_sha = repo.commit("Edit", "1700000200 +0000");

        let history = file_history(&repo.git, "new.txt", "HEAD").unwrap();

        let shas: Vec<&str> = history.iter().map(|entry| entry.sha.as_str()).collect();
        assert_eq!(
            shas,
            vec![edit_sha.as_str(), rename_sha.as_str(), add_sha.as_str()]
        );
        assert_eq!(
            history[1].status,
            FileStatus::Renamed {
                old_path: "old.txt".into()
            }
        );
        assert_eq!(history[2].path, "old.txt");
        assert_eq!(history[0].author, "Ada Lovelace");
        assert_eq!(history[0].date_seconds, 1700000200);

        repo.write("new.txt", "one\ntwo\nthree\nfour\nfive\nsix\n");
        let blame = blame(&repo.git, "new.txt", None).unwrap();
        let line_shas: Vec<&str> = blame.lines.iter().map(|line| line.sha.as_str()).collect();
        assert_eq!(line_shas[0], add_sha);
        assert_eq!(line_shas[4], edit_sha);
        assert!(!blame.commits[line_shas[5]].committed);
        assert_eq!(blame.commits[&add_sha].path, "old.txt");

        let at_rename = super::blame(&repo.git, "new.txt", Some(&rename_sha)).unwrap();
        assert_eq!(at_rename.lines.len(), 4);
        assert!(repo.path().join("new.txt").exists());
    }
}
