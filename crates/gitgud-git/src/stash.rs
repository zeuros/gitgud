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

    /// The commit holding the stashed untracked files, when `stash -u` made one.
    pub fn untracked_sha(&self) -> Option<&str> {
        self.parent_shas.get(2).map(String::as_str)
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
    let (records, _) = fields.as_chunks::<FIELD_COUNT>();
    records
        .iter()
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
mod tests;
