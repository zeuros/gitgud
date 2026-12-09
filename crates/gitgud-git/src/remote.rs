//! Remotes and their fetch urls (`git remote -v`).

use crate::{Git, Result};

#[derive(Clone, Debug, PartialEq)]
pub struct Remote {
    pub name: String,
    pub url: String,
}

pub fn remotes(git: &Git) -> Result<Vec<Remote>> {
    Ok(parse_remotes(&git.run(&["remote", "-v"])?))
}

/// One remote per `name\turl (fetch)` line; push lines are skipped.
pub fn parse_remotes(output: &str) -> Vec<Remote> {
    output
        .lines()
        .filter_map(|line| {
            let (name, url) = line.strip_suffix(" (fetch)")?.split_once('\t')?;
            let is_name = !name.is_empty() && !name.contains(char::is_whitespace);
            is_name.then(|| Remote {
                name: name.to_string(),
                url: url.to_string(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests;
