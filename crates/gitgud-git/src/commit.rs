//! Commits and the files they change, as the log and diff readers return them.

use std::collections::HashMap;
use std::fmt;

/// A `token: value` trailer of a commit message, as `git interpret-trailers` reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Trailer {
    pub token: String,
    pub value: String,
}

/// Name, email and date of a commit's author or committer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CommitIdentity {
    pub name: String,
    pub email: String,
    pub date_seconds: i64,
    pub timezone_offset_minutes: i32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Commit {
    pub sha: String,
    pub short_sha: String,
    /// The first line of the message.
    pub summary: String,
    /// The message without its first line.
    pub body: String,
    /// The refs pointing at the commit, as `%D` lists them: `HEAD -> main, origin/main, tag: v1`.
    pub branches: String,
    /// The ref the commit was reached from (`%S`, with `--source`).
    pub source: String,
    pub author: CommitIdentity,
    pub committer: CommitIdentity,
    pub parent_shas: Vec<String>,
    pub trailers: Vec<Trailer>,
    pub tags: Vec<String>,
}

/// How a file changed in a commit.
#[derive(Clone, Debug, PartialEq)]
pub enum FileStatus {
    New,
    Modified,
    Deleted,
    Renamed { old_path: String },
    Copied { old_path: String },
}

/// A file changed in a commit, or between two commits.
#[derive(Clone, Debug, PartialEq)]
pub struct CommittedFileChange {
    pub path: String,
    pub status: FileStatus,
    pub commitish: String,
    /// Revision to diff against instead of the commit's parent: the older commit of a 2-commit range.
    pub base_commitish: Option<String>,
}

/// The files changed in one or more commits.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChangeSet {
    pub files: Vec<CommittedFileChange>,
    pub lines_added: usize,
    pub lines_deleted: usize,
}

/// Parses `token<separator>value` lines, skipping lines with no separator after a token.
pub fn parse_unfolded_trailers(trailers: &str, separators: &str) -> Vec<Trailer> {
    trailers
        .split('\n')
        .filter_map(|line| parse_unfolded_trailer(line, separators))
        .collect()
}

fn parse_unfolded_trailer(line: &str, separators: &str) -> Option<Trailer> {
    separators.chars().find_map(|separator| {
        let index = line.find(separator).filter(|&index| index > 0)?;
        Some(Trailer {
            token: line[..index].trim().to_string(),
            value: line[index + separator.len_utf8()..].trim().to_string(),
        })
    })
}

impl CommitIdentity {
    /// Parses a git ident with a raw date: `Name <email> 1475670580 +0200`.
    pub fn parse(identity: &str) -> Option<CommitIdentity> {
        let (name, rest) = identity.split_once(" <")?;
        let (email, date) = rest.rsplit_once("> ")?;
        let mut date_parts = date.split(' ');
        let date_seconds = date_parts.next()?.parse().ok()?;
        let timezone = date_parts.next()?;
        let (sign, digits) = match timezone.strip_prefix('-') {
            Some(digits) => (-1, digits),
            None => (1, timezone.strip_prefix('+').unwrap_or(timezone)),
        };
        if digits.len() < 4 || !digits[..4].bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let hours: i32 = digits[..2].parse().ok()?;
        let minutes: i32 = digits[2..4].parse().ok()?;
        Some(CommitIdentity {
            name: name.to_string(),
            email: email.to_string(),
            date_seconds,
            timezone_offset_minutes: sign * (hours * 60 + minutes),
        })
    }

    /// Up to two uppercase initials of the name: `Ada Lovelace` gives `AL`.
    pub fn initials(&self) -> String {
        self.name
            .split(' ')
            .take(2)
            .filter_map(|word| word.chars().next())
            .flat_map(char::to_uppercase)
            .collect()
    }

    pub fn has_name(&self) -> bool {
        !self.name.is_empty()
    }
}

impl fmt::Display for CommitIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} <{}>", self.name, self.email)
    }
}

impl Commit {
    /// Whether the author and the committer are the same person.
    pub fn authored_by_committer(&self) -> bool {
        self.author.name == self.committer.name && self.author.email == self.committer.email
    }

    pub fn is_merge(&self) -> bool {
        self.parent_shas.len() > 1
    }

    pub fn is_root(&self) -> bool {
        self.parent_shas.is_empty()
    }
}

impl FileStatus {
    pub fn is_copy_or_rename(&self) -> bool {
        matches!(self, FileStatus::Renamed { .. } | FileStatus::Copied { .. })
    }
}

impl CommittedFileChange {
    /// The revision the diff starts from: the base of a range, else the commit's parent.
    pub fn before_revision(&self) -> String {
        match &self.base_commitish {
            Some(base) => base.clone(),
            None => format!("{}^", self.commitish),
        }
    }
}

/// The SHA shortened to 6 characters.
pub fn short(sha: &str) -> &str {
    sha.get(..6).unwrap_or(sha)
}

/// Stashes by the commit they were made on (their second parent, the index commit).
pub fn stashes_by_index_parent(stashes: &[Commit]) -> HashMap<&str, &Commit> {
    stashes
        .iter()
        .filter_map(|stash| Some((stash.parent_shas.get(1)?.as_str(), stash)))
        .collect()
}

/// The untracked-files commits of stashes (their third parent).
pub fn stash_untracked_children(stashes: &[Commit]) -> Vec<&str> {
    stashes
        .iter()
        .filter_map(|stash| stash.parent_shas.get(2).map(String::as_str))
        .collect()
}

/// The commit `generations` first parents below `sha`, within `log`.
pub fn first_parent_ancestor<'a>(
    log: &'a [Commit],
    sha: &str,
    generations: usize,
) -> Option<&'a Commit> {
    let mut commit = log.iter().find(|commit| commit.sha == sha)?;
    for _ in 0..generations {
        let parent_sha = commit.parent_shas.first()?;
        commit = log.iter().find(|commit| &commit.sha == parent_sha)?;
    }
    Some(commit)
}

/// The commit HEAD points to: a bare `HEAD` when detached, else `HEAD -> <branch>`.
pub fn find_current_head_commit(log: &[Commit]) -> Option<&Commit> {
    let has_ref =
        |commit: &Commit, matches: fn(&str) -> bool| commit.branches.split(", ").any(matches);
    log.iter()
        .find(|commit| has_ref(commit, |name| name == "HEAD"))
        .or_else(|| {
            log.iter()
                .find(|commit| has_ref(commit, |name| name.starts_with("HEAD ->")))
        })
}

#[cfg(test)]
pub(crate) mod test_repo {
    use std::path::Path;

    use crate::Git;

    /// A git repository in a temp dir, committed to as Ada.
    pub struct TestRepo {
        pub dir: tempfile::TempDir,
        pub git: Git,
    }

    impl TestRepo {
        pub fn new() -> TestRepo {
            let dir = tempfile::tempdir().unwrap();
            let git = Git::new(dir.path());
            git.run(&["init", "-q", "-b", "main"]).unwrap();
            TestRepo { dir, git }
        }

        pub fn write(&self, path: &str, content: &str) {
            let file_path = self.dir.path().join(path);
            std::fs::create_dir_all(file_path.parent().unwrap()).unwrap();
            std::fs::write(file_path, content).unwrap();
        }

        pub fn path(&self) -> &Path {
            self.dir.path()
        }

        /// Stages everything and commits it at `date` (`<seconds> <timezone>`), returning the SHA.
        pub fn commit(&self, message: &str, date: &str) -> String {
            self.git.run(&["add", "-A"]).unwrap();
            self.run_as_ada(&[
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                message,
                "--date",
                date,
            ]);
            self.git
                .run(&["rev-parse", "HEAD"])
                .unwrap()
                .trim()
                .to_string()
        }

        pub fn run_as_ada(&self, args: &[&str]) -> String {
            let identity = [
                "-c",
                "user.name=Ada Lovelace",
                "-c",
                "user.email=ada@example.com",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "tag.gpgsign=false",
            ];
            let all_args: Vec<&str> = identity.iter().chain(args).copied().collect();
            self.git.run(&all_args).unwrap()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn commit(sha: &str, branches: &str, parent_shas: &[&str]) -> Commit {
        Commit {
            sha: sha.into(),
            branches: branches.into(),
            parent_shas: parent_shas.iter().map(|sha| sha.to_string()).collect(),
            ..Commit::default()
        }
    }

    #[test]
    fn parses_an_identity() {
        let identity =
            CommitIdentity::parse("Markus Olsson <j.markus.olsson@gmail.com> 1475670580 +0200")
                .unwrap();
        assert_eq!(identity.name, "Markus Olsson");
        assert_eq!(identity.email, "j.markus.olsson@gmail.com");
        assert_eq!(identity.date_seconds, 1475670580);
        assert_eq!(identity.timezone_offset_minutes, 120);
        assert_eq!(
            identity.to_string(),
            "Markus Olsson <j.markus.olsson@gmail.com>"
        );
    }

    #[test]
    fn parses_negative_offsets_and_empty_names() {
        let identity = CommitIdentity::parse(" <> 0 -0130").unwrap();
        assert_eq!(identity.name, "");
        assert_eq!(identity.email, "");
        assert_eq!(identity.timezone_offset_minutes, -90);
        assert!(!identity.has_name());
    }

    #[test]
    fn rejects_an_invalid_identity() {
        assert_eq!(CommitIdentity::parse("Ada ada@x 12 +0000"), None);
        assert_eq!(CommitIdentity::parse("Ada <ada@x> yesterday +0000"), None);
        assert_eq!(CommitIdentity::parse("Ada <ada@x> 12 UTC"), None);
    }

    #[test]
    fn makes_initials() {
        let identity = |name: &str| CommitIdentity {
            name: name.into(),
            ..CommitIdentity::default()
        };
        assert_eq!(identity("ada byron lovelace").initials(), "AB");
        assert_eq!(identity("Zeuros").initials(), "Z");
    }

    #[test]
    fn parses_trailers() {
        let trailers = parse_unfolded_trailers(
            "Signed-off-by: Ada <ada@x>\nno separator\n:empty token\nFixes: #12",
            ":",
        );
        assert_eq!(
            trailers,
            vec![
                Trailer {
                    token: "Signed-off-by".into(),
                    value: "Ada <ada@x>".into()
                },
                Trailer {
                    token: "Fixes".into(),
                    value: "#12".into()
                },
            ]
        );
    }

    #[test]
    fn tells_merges_and_roots() {
        assert!(commit("m", "", &["a", "b"]).is_merge());
        assert!(commit("r", "", &[]).is_root());
        assert!(!commit("c", "", &["a"]).is_merge());
    }

    #[test]
    fn diffs_against_the_parent_or_the_base() {
        let mut file = CommittedFileChange {
            path: "a".into(),
            status: FileStatus::Modified,
            commitish: "sha".into(),
            base_commitish: None,
        };
        assert_eq!(file.before_revision(), "sha^");
        file.base_commitish = Some("older".into());
        assert_eq!(file.before_revision(), "older");
    }

    #[test]
    fn maps_stashes_to_their_parents() {
        let stashes = [
            commit("s1", "", &["h", "i1"]),
            commit("s2", "", &["h", "i2", "u2"]),
        ];
        let by_index_parent = stashes_by_index_parent(&stashes);
        assert_eq!(by_index_parent["i1"].sha, "s1");
        assert_eq!(by_index_parent["i2"].sha, "s2");
        assert_eq!(stash_untracked_children(&stashes), vec!["u2"]);
    }

    #[test]
    fn walks_first_parents() {
        let log = [
            commit("c", "", &["b", "x"]),
            commit("b", "", &["a"]),
            commit("a", "", &[]),
        ];
        assert_eq!(first_parent_ancestor(&log, "c", 0).unwrap().sha, "c");
        assert_eq!(first_parent_ancestor(&log, "c", 2).unwrap().sha, "a");
        assert_eq!(first_parent_ancestor(&log, "c", 3), None);
    }

    #[test]
    fn finds_the_head_commit_detached_first() {
        let attached = [
            commit("a", "origin/main", &[]),
            commit("b", "HEAD -> main, origin/HEAD", &[]),
        ];
        assert_eq!(find_current_head_commit(&attached).unwrap().sha, "b");

        let detached = [
            commit("a", "HEAD -> main", &[]),
            commit("b", "tag: v1, HEAD", &[]),
        ];
        assert_eq!(find_current_head_commit(&detached).unwrap().sha, "b");

        assert_eq!(find_current_head_commit(&[commit("a", "main", &[])]), None);
    }

    #[test]
    fn shortens_shas() {
        assert_eq!(short("0123456789"), "012345");
        assert_eq!(short("abc"), "abc");
    }
}
