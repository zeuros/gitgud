//! How far local branches are from their upstream (`git rev-list --count --left-right`).

use std::collections::HashMap;

use gitgud_git::branch::Branch;
use gitgud_git::{Error, Git, Result};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AheadBehind {
    /// Commits `reference` has that `other_reference` lacks.
    pub ahead: u32,
    /// Commits `other_reference` has that `reference` lacks.
    pub behind: u32,
}

impl AheadBehind {
    pub fn is_diverged(&self) -> bool {
        self.ahead > 0 && self.behind > 0
    }
}

/// Errors when either reference doesn't exist.
pub fn ahead_behind(git: &Git, reference: &str, other_reference: &str) -> Result<AheadBehind> {
    let range = format!("{reference}...{other_reference}");
    let output = git.run(&["rev-list", "--count", "--left-right", &range])?;
    parse_counts(&output)
}

fn parse_counts(output: &str) -> Result<AheadBehind> {
    let parse = |field: Option<&str>| field.and_then(|count| count.parse().ok());
    let mut fields = output.split_whitespace();
    match (parse(fields.next()), parse(fields.next())) {
        (Some(ahead), Some(behind)) => Ok(AheadBehind { ahead, behind }),
        _ => Err(Error::Parse(output.trim().to_string())),
    }
}

/// Counts by local branch name, for the branches that have an upstream. A branch whose upstream is gone has none.
pub fn tracked_branch_counts(git: &Git, branches: &[Branch]) -> HashMap<String, AheadBehind> {
    branches
        .iter()
        .filter(|branch| branch.is_local())
        .filter_map(|branch| {
            let upstream = branch.upstream.as_ref()?;
            let counts =
                ahead_behind(git, &branch.ref_name, &format!("refs/remotes/{upstream}")).ok()?;
            Some((branch.name.clone(), counts))
        })
        .collect()
}

#[cfg(test)]
mod tests;
