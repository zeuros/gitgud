//! Where `git push` sends a local branch: its push remote (`branch.<name>.pushRemote`, else `remote.pushDefault`), else its upstream.

use std::collections::HashMap;

use super::{Branch, parse_remote};
use crate::{Error, Git, Result};

/// The configured push remotes: the default one, and each branch's own.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PushRemotes {
    pub default_remote_name: Option<String>,
    pub remote_name_by_branch_name: HashMap<String, String>,
}

pub fn push_remotes(git: &Git) -> Result<PushRemotes> {
    let pattern = r"^(remote\.pushdefault|branch\..*\.pushremote)$";
    match git.run(&["config", "--get-regexp", pattern]) {
        Ok(output) => Ok(parse_push_remotes(&output)),
        // Exits with 1 when no key matches.
        Err(Error::Git {
            status: Some(1), ..
        }) => Ok(PushRemotes::default()),
        Err(error) => Err(error),
    }
}

/// Parses `git config --get-regexp` lines: `remote.pushdefault fork`, `branch.feat/x.pushremote fork`.
pub fn parse_push_remotes(output: &str) -> PushRemotes {
    let mut push_remotes = PushRemotes::default();
    for line in output.lines() {
        let Some((key, remote_name)) = line.split_once(' ') else {
            continue;
        };
        if key == "remote.pushdefault" {
            push_remotes.default_remote_name = Some(remote_name.to_string());
        } else if let Some(branch_name) = key
            .strip_prefix("branch.")
            .and_then(|rest| rest.strip_suffix(".pushremote"))
        {
            push_remotes
                .remote_name_by_branch_name
                .insert(branch_name.to_string(), remote_name.to_string());
        }
    }
    push_remotes
}

/// The remote branch `git push` updates, e.g. `fork/feat/x`: the same name on a push remote other than the upstream's, else the upstream.
pub fn push_target(branch: &Branch, push_remotes: &PushRemotes) -> Option<String> {
    let push_remote_name = push_remotes
        .remote_name_by_branch_name
        .get(&branch.name)
        .or(push_remotes.default_remote_name.as_ref());
    match (push_remote_name, &branch.upstream) {
        (Some(push_remote_name), Some(upstream))
            if parse_remote(upstream).remote == *push_remote_name =>
        {
            Some(upstream.clone())
        }
        (Some(push_remote_name), _) => Some(format!("{push_remote_name}/{}", branch.name)),
        (None, upstream) => upstream.clone(),
    }
}

#[cfg(test)]
mod tests;
