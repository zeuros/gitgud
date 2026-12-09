//! Worktrees (`git worktree list --porcelain`) and paths around them.

use std::collections::HashMap;

use crate::{Git, Result};

#[derive(Clone, Debug, PartialEq)]
pub struct Worktree {
    pub path: String,
    pub head_sha: String,
    /// Short name of the branch checked out, `None` when detached.
    pub branch_name: Option<String>,
    pub is_detached: bool,
    /// The first entry: the main worktree.
    pub is_main: bool,
    pub is_locked: bool,
    pub lock_reason: Option<String>,
}

pub fn worktrees(git: &Git) -> Result<Vec<Worktree>> {
    Ok(parse_worktrees(&git.run(&[
        "worktree",
        "list",
        "--porcelain",
    ])?))
}

/// Parses `worktree list --porcelain`: one block of `key value` lines per worktree.
pub fn parse_worktrees(output: &str) -> Vec<Worktree> {
    output
        .split("\n\n")
        .filter(|block| !block.trim().is_empty())
        .enumerate()
        .map(|(index, block)| {
            let value_of = |key: &str| {
                block.lines().find_map(|line| {
                    let (line_key, value) = line.split_once(' ').unwrap_or((line, ""));
                    (line_key == key).then_some(value)
                })
            };
            let lock_reason = value_of("locked");
            Worktree {
                path: without_trailing_slash(value_of("worktree").unwrap_or_default()).to_string(),
                head_sha: value_of("HEAD").unwrap_or_default().to_string(),
                branch_name: value_of("branch").map(|branch| {
                    branch
                        .strip_prefix("refs/heads/")
                        .unwrap_or(branch)
                        .to_string()
                }),
                is_detached: value_of("detached").is_some(),
                is_main: index == 0,
                is_locked: lock_reason.is_some(),
                lock_reason: lock_reason
                    .filter(|reason| !reason.is_empty())
                    .map(String::from),
            }
        })
        .collect()
}

/// A path without its trailing separators, a root kept; paths are compared after this.
pub fn without_trailing_slash(path: &str) -> &str {
    let trimmed = path.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() {
        // A root: keep its first character.
        &path[..path.len().min(1)]
    } else {
        trimmed
    }
}

/// The worktree's folder name.
pub fn worktree_name(path: &str) -> &str {
    path.split(['/', '\\'])
        .rfind(|part| !part.is_empty())
        .unwrap_or(path)
}

/// The main worktree's path when `path` is a linked worktree, from git's common dir; `None` otherwise.
pub fn main_worktree_of<'a>(common_dir: &'a str, path: &str) -> Option<&'a str> {
    let without_separator = common_dir.strip_suffix(['/', '\\']).unwrap_or(common_dir);
    let main_worktree_path = without_separator
        .strip_suffix(".git")?
        .strip_suffix(['/', '\\'])?;
    (main_worktree_path != path).then_some(main_worktree_path)
}

/// Branches checked out in the other worktrees, name to worktree path: git won't move or delete them from `path`.
pub fn branches_checked_out_elsewhere(
    worktrees: &[Worktree],
    path: Option<&str>,
) -> HashMap<String, String> {
    worktrees
        .iter()
        .filter(|worktree| Some(worktree.path.as_str()) != path)
        .filter_map(|worktree| Some((worktree.branch_name.clone()?, worktree.path.clone())))
        .collect()
}

#[cfg(test)]
mod tests;
