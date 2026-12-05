//! Stashes (`git stash list`).

use crate::{Error, Git, Result};

#[derive(Clone, Debug, PartialEq)]
pub struct Stash {
    pub sha: String,
    /// `stash@{0}`, what `git stash apply` and `drop` take.
    pub stash_ref: String,
    pub summary: String,
    /// The commit stashed on, the index, then the untracked files if any.
    pub parent_shas: Vec<String>,
    pub author_name: String,
    pub author_email: String,
    /// Seconds since the epoch.
    pub author_timestamp: i64,
    /// Seconds since the epoch.
    pub committer_timestamp: i64,
}

impl Stash {
    /// The commit holding the stashed index.
    pub fn index_sha(&self) -> Option<&str> {
        self.parent_shas.get(1).map(String::as_str)
    }
}

const FIELD_COUNT: usize = 8;
const FORMAT: &str = "--format=%H%x00%gd%x00%s%x00%P%x00%an%x00%ae%x00%at%x00%ct";

pub fn stashes(git: &Git) -> Result<Vec<Stash>> {
    let output = git.run(&["stash", "list", "-z", "--no-color", FORMAT])?;
    parse_stashes(&output)
}

/// Parses `stash list -z` in [`FORMAT`]: NUL-separated fields, NUL after each record.
pub fn parse_stashes(output: &str) -> Result<Vec<Stash>> {
    let mut fields: Vec<&str> = output.split('\0').collect();
    if fields.last() == Some(&"") {
        fields.pop();
    }
    if !fields.len().is_multiple_of(FIELD_COUNT) {
        return Err(Error::Parse(format!("stash list: {output:?}")));
    }
    fields
        .chunks_exact(FIELD_COUNT)
        .map(|record| {
            Ok(Stash {
                sha: record[0].to_string(),
                stash_ref: record[1].to_string(),
                summary: record[2].to_string(),
                parent_shas: record[3].split_whitespace().map(String::from).collect(),
                author_name: record[4].to_string(),
                author_email: record[5].to_string(),
                author_timestamp: parse_timestamp(record[6])?,
                committer_timestamp: parse_timestamp(record[7])?,
            })
        })
        .collect()
}

fn parse_timestamp(text: &str) -> Result<i64> {
    text.parse()
        .map_err(|_| Error::Parse(format!("timestamp: {text:?}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::branch::tests::test_repo;

    #[test]
    fn parses_records_keeping_empty_fields() {
        let output = [
            "aaa",
            "stash@{0}",
            "",
            "p1 p2 p3",
            "Me",
            "me@example.com",
            "100",
            "200",
            "bbb",
            "stash@{1}",
            "WIP on main",
            "p1 p2",
            "Me",
            "me@example.com",
            "300",
            "400",
            "",
        ]
        .join("\0");
        let stashes = parse_stashes(&output).unwrap();
        assert_eq!(stashes.len(), 2);
        assert_eq!(stashes[0].summary, "");
        assert_eq!(stashes[0].parent_shas, ["p1", "p2", "p3"]);
        assert_eq!(stashes[1].stash_ref, "stash@{1}");
        assert_eq!(stashes[1].index_sha(), Some("p2"));
        assert_eq!(stashes[1].committer_timestamp, 400);
    }

    #[test]
    fn rejects_a_truncated_record() {
        assert!(parse_stashes("aaa\0stash@{0}\0").is_err());
        assert_eq!(parse_stashes("").unwrap(), []);
    }

    #[test]
    fn reads_stashes_from_git() {
        let (dir, git) = test_repo();
        assert_eq!(stashes(&git).unwrap(), []);

        std::fs::write(dir.path().join("untracked.txt"), "work").unwrap();
        git.run(&[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "stash",
            "push",
            "-q",
            "-u",
            "-m",
            "my work",
        ])
        .unwrap();

        let stashes = stashes(&git).unwrap();
        assert_eq!(stashes.len(), 1);
        assert_eq!(stashes[0].stash_ref, "stash@{0}");
        assert_eq!(stashes[0].summary, "On main: my work");
        assert_eq!(stashes[0].parent_shas.len(), 3);
        assert_eq!(stashes[0].author_name, "Test");
    }
}
