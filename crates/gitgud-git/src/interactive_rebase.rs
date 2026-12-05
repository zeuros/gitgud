//! Interactive rebase planning: the commits offered, their checks and the todo they make.

use std::path::{Path, PathBuf};

use crate::git_path::amend_from_file;
use crate::{Git, Result};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RebaseAction {
    Pick,
    Reword,
    Squash,
    Fixup,
    Drop,
}

impl RebaseAction {
    /// The todo command.
    pub fn command(self) -> &'static str {
        match self {
            RebaseAction::Pick => "pick",
            RebaseAction::Reword => "reword",
            RebaseAction::Squash => "squash",
            RebaseAction::Fixup => "fixup",
            RebaseAction::Drop => "drop",
        }
    }

    fn melds(self) -> bool {
        matches!(self, RebaseAction::Squash | RebaseAction::Fixup)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RebaseEntry {
    pub sha: String,
    pub author: String,
    /// Full message, edited by the user when rewording.
    pub message: String,
    pub action: RebaseAction,
}

const FIELD: char = '\x1f';
const RECORD: char = '\x1e';

pub const REBASE_LOG_FORMAT: &str = "--format=%H\x1f%an\x1f%B\x1e";

/// Parses `git log REBASE_LOG_FORMAT`, newest first like the log.
pub fn parse_rebase_log(output: &str) -> Vec<RebaseEntry> {
    output
        .split(RECORD)
        .map(|record| record.trim_start_matches('\n'))
        .filter(|record| !record.is_empty())
        .map(|record| {
            let mut fields = record.splitn(3, FIELD);
            let mut next = || fields.next().unwrap_or_default().to_string();
            RebaseEntry {
                sha: next(),
                author: next(),
                message: next().trim().to_string(),
                action: RebaseAction::Pick,
            }
        })
        .collect()
}

/// The first line of a message.
pub fn summary(message: &str) -> &str {
    message.split('\n').next().unwrap_or_default()
}

/// Why these entries (newest first) can't be rebased as they are; `None` when they can.
pub fn invalid_rebase_reason(entries: &[RebaseEntry]) -> Option<&'static str> {
    let oldest_kept = entries
        .iter()
        .rev()
        .find(|entry| entry.action != RebaseAction::Drop);
    if oldest_kept.is_some_and(|entry| entry.action.melds()) {
        return Some("The oldest commit has no commit below to be squashed into");
    }
    if entries
        .iter()
        .any(|entry| entry.action == RebaseAction::Reword && entry.message.trim().is_empty())
    {
        return Some("A reworded commit needs a message");
    }
    None
}

/// The file a reworded commit's message is amended from.
pub fn reword_message_file(git_dir: &Path, sha: &str) -> PathBuf {
    git_dir.join(format!("gitgud-reword-{sha}"))
}

/// Todo lines (oldest first) for these entries (newest first).
pub fn build_rebase_todo(entries: &[RebaseEntry], git_dir: &Path) -> Vec<String> {
    entries
        .iter()
        .rev()
        .flat_map(|entry| match entry.action {
            // git's own reword opens an editor: amend from a message file instead.
            RebaseAction::Reword => vec![
                format!("pick {}", entry.sha),
                amend_from_file(&reword_message_file(git_dir, &entry.sha)),
            ],
            action => vec![format!("{} {}", action.command(), entry.sha)],
        })
        .collect()
}

/// Writes the reworded entries' messages where their amend lines read them.
pub fn write_reword_messages(entries: &[RebaseEntry], git_dir: &Path) -> std::io::Result<()> {
    entries
        .iter()
        .filter(|entry| entry.action == RebaseAction::Reword)
        .try_for_each(|entry| {
            std::fs::write(reword_message_file(git_dir, &entry.sha), &entry.message)
        })
}

/// The commits to offer: HEAD's non-merge commits not in `base` (all of them without one), and how many merges are left out.
pub fn rebase_entries(git: &Git, base: Option<&str>) -> Result<(Vec<RebaseEntry>, usize)> {
    let range = base.map_or("HEAD".to_string(), |base| format!("{base}..HEAD"));
    let log = git.run(&["log", REBASE_LOG_FORMAT, "--no-merges", &range])?;
    let merges_count = git.run(&["rev-list", "--count", "--merges", &range])?;
    Ok((
        parse_rebase_log(&log),
        merges_count.trim().parse().unwrap_or_default(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::status::test_repo::TestRepo;

    fn entry(sha: &str, action: RebaseAction) -> RebaseEntry {
        RebaseEntry {
            sha: sha.into(),
            author: "me".into(),
            message: sha.into(),
            action,
        }
    }

    #[test]
    fn parses_the_log_keeping_multi_line_messages() {
        let entries = parse_rebase_log(
            "bbb\x1fAda\x1fSecond\n\nWith a body\n\x1e\naaa\x1fBob\x1fFirst\n\x1e\n",
        );
        assert_eq!(
            entries,
            vec![
                RebaseEntry {
                    sha: "bbb".into(),
                    author: "Ada".into(),
                    message: "Second\n\nWith a body".into(),
                    action: RebaseAction::Pick,
                },
                RebaseEntry {
                    sha: "aaa".into(),
                    author: "Bob".into(),
                    message: "First".into(),
                    action: RebaseAction::Pick,
                },
            ]
        );
    }

    #[test]
    fn writes_the_todo_oldest_first() {
        let entries = [
            entry("c", RebaseAction::Fixup),
            entry("b", RebaseAction::Drop),
            entry("a", RebaseAction::Pick),
        ];
        assert_eq!(
            build_rebase_todo(&entries, Path::new("/repo/.git")),
            ["pick a", "drop b", "fixup c"]
        );
    }

    #[test]
    fn rewords_by_amending_from_a_message_file() {
        let entries = [
            entry("b", RebaseAction::Reword),
            entry("a", RebaseAction::Pick),
        ];
        assert_eq!(
            build_rebase_todo(&entries, Path::new("/repo/.git")),
            [
                "pick a",
                "pick b",
                "exec git commit --amend -F '/repo/.git/gitgud-reword-b' && rm '/repo/.git/gitgud-reword-b'",
            ]
        );
    }

    #[test]
    fn refuses_to_squash_the_oldest_kept_commit() {
        use RebaseAction::*;
        assert!(invalid_rebase_reason(&[entry("b", Pick), entry("a", Squash)]).is_some());
        assert!(
            invalid_rebase_reason(&[entry("c", Pick), entry("b", Fixup), entry("a", Drop)])
                .is_some()
        );
        assert!(invalid_rebase_reason(&[entry("b", Squash), entry("a", Pick)]).is_none());
        assert!(invalid_rebase_reason(&[entry("a", Drop)]).is_none());
    }

    #[test]
    fn refuses_an_empty_reworded_message() {
        let mut reworded = entry("a", RebaseAction::Reword);
        reworded.message = " ".into();
        assert!(invalid_rebase_reason(&[reworded]).is_some());
    }

    #[test]
    fn summary_is_the_first_line() {
        assert_eq!(summary("Title\n\nBody"), "Title");
    }

    #[test]
    fn offers_the_real_commits_above_the_base() {
        let repo = TestRepo::new();
        let base = repo.head();
        repo.commit("b", "b", "add b\n\nbody");
        repo.commit("c", "c", "add c");

        let (entries, merges_count) = rebase_entries(&repo.git(), Some(&base)).unwrap();

        let messages: Vec<&str> = entries.iter().map(|entry| entry.message.as_str()).collect();
        assert_eq!(messages, ["add c", "add b\n\nbody"]);
        assert_eq!(entries[0].author, "Solaire");
        assert_eq!(merges_count, 0);
        assert_eq!(rebase_entries(&repo.git(), None).unwrap().0.len(), 3);
    }
}
