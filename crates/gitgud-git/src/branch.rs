//! Local and remote branches (`git for-each-ref refs/heads refs/remotes`).

use crate::{Error, Git, Result};

mod push;
pub use push::{PushRemotes, parse_push_remotes, push_remotes, push_target};

/// Local sorts before remote.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BranchType {
    Local,
    Remote,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Branch {
    /// Short name: `main`, or `origin/main` for a remote branch.
    pub name: String,
    /// The upstream's short name, e.g. `origin/main`.
    pub upstream: Option<String>,
    /// The remote branch `git push` updates, e.g. `fork/main`; see [`push_target`].
    pub push_target: Option<String>,
    pub tip_sha: String,
    pub branch_type: BranchType,
    /// Full ref name, e.g. `refs/heads/main`.
    pub ref_name: String,
    /// Checked out (local), or pointed by `origin/HEAD` (remote).
    pub is_head_pointed: bool,
}

impl Branch {
    pub fn is_local(&self) -> bool {
        self.branch_type == BranchType::Local
    }

    pub fn is_remote(&self) -> bool {
        self.branch_type == BranchType::Remote
    }
}

const FORMAT: &str = "--format=%(refname)%00%(refname:short)%00%(upstream:short)%00%(objectname)%00%(symref)%00%(HEAD)";

pub fn branches(git: &Git) -> Result<Vec<Branch>> {
    let output = git.run(&["for-each-ref", "refs/heads", "refs/remotes", FORMAT])?;
    let mut branches = parse_branches(&output)?;
    let push_remotes = push_remotes(git)?;
    for branch in branches.iter_mut().filter(|branch| branch.is_local()) {
        branch.push_target = push_target(branch, &push_remotes);
    }
    Ok(branches)
}

/// Parses `for-each-ref` lines in [`FORMAT`]; symbolic refs are left out, push targets are the upstreams.
pub fn parse_branches(output: &str) -> Result<Vec<Branch>> {
    let mut remote_head_target = None;
    let mut branches = Vec::new();
    for line in output.lines().filter(|line| !line.trim().is_empty()) {
        let fields: Vec<&str> = line.split('\0').collect();
        let [ref_name, short_name, upstream, sha, symref, head] = fields[..] else {
            return Err(Error::Parse(format!("for-each-ref line: {line:?}")));
        };
        if !symref.is_empty() || ref_name == "refs/heads/origin/HEAD" {
            if ref_name == "refs/remotes/origin/HEAD" {
                remote_head_target = Some(symref.to_string());
            }
            continue;
        }
        branches.push(Branch {
            name: short_name.to_string(),
            upstream: (!upstream.is_empty()).then(|| upstream.to_string()),
            push_target: (!upstream.is_empty()).then(|| upstream.to_string()),
            tip_sha: sha.to_string(),
            branch_type: if ref_name.starts_with("refs/heads/") {
                BranchType::Local
            } else {
                BranchType::Remote
            },
            ref_name: ref_name.to_string(),
            is_head_pointed: head == "*",
        });
    }
    for branch in &mut branches {
        if remote_head_target.as_deref() == Some(branch.ref_name.as_str()) {
            branch.is_head_pointed = true;
        }
    }
    Ok(branches)
}

/// HEAD's sha when detached, `None` when on a branch.
pub fn detached_head_sha(git: &Git) -> Result<Option<String>> {
    match git.run(&["symbolic-ref", "-q", "HEAD"]) {
        Ok(_) => Ok(None),
        Err(Error::Git { .. }) => Ok(Some(git.run(&["rev-parse", "HEAD"])?.trim().to_string())),
        Err(error) => Err(error),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RemoteAndBranch {
    pub remote: String,
    pub branch: String,
}

/// Splits `origin/feature/x` at the first slash.
pub fn parse_remote(name: &str) -> RemoteAndBranch {
    let (remote, branch) = name.split_once('/').unwrap_or(("", name));
    RemoteAndBranch {
        remote: remote.to_string(),
        branch: branch.to_string(),
    }
}

/// The remote already holding a branch of that name, else origin, else the first one.
pub fn default_upstream_remote<'a>(
    remote_names: &'a [String],
    branch_name: &str,
    remote_branches: &[Branch],
) -> Option<&'a str> {
    remote_names
        .iter()
        .find(|remote_name| {
            let name = format!("{remote_name}/{branch_name}");
            remote_branches.iter().any(|branch| branch.name == name)
        })
        .or_else(|| {
            remote_names
                .iter()
                .find(|remote_name| *remote_name == "origin")
        })
        .or_else(|| remote_names.first())
        .map(String::as_str)
}

/// A local branch's upstream, else its name on origin.
pub fn upstream_of(local_branch: &Branch) -> String {
    local_branch
        .upstream
        .clone()
        .unwrap_or_else(|| format!("origin/{}", local_branch.name))
}

/// A remote branch itself, or a local branch's upstream.
pub fn remote_ref_of(branch: &Branch) -> String {
    if branch.is_remote() {
        branch.name.clone()
    } else {
        upstream_of(branch)
    }
}

/// The local branch tracking a remote branch, else the one with its name.
pub fn local_branch_of<'a>(remote_branch: &Branch, branches: &'a [Branch]) -> Option<&'a Branch> {
    let mut local_branches = branches.iter().filter(|branch| branch.is_local());
    let branch_name = parse_remote(&remote_branch.name).branch;
    local_branches
        .clone()
        .find(|branch| branch.upstream.as_deref() == Some(remote_branch.name.as_str()))
        .or_else(|| local_branches.find(|branch| branch.name == branch_name))
}

/// A branch name without its `origin/` prefix.
pub fn normalized_branch_name(name: &str) -> &str {
    name.strip_prefix("origin/").unwrap_or(name)
}

/// A local branch and the remote branch shown with it, in one chip.
#[derive(Clone, Debug, PartialEq)]
pub struct LocalAndRemoteBranch<'a> {
    pub local_branch: Option<&'a Branch>,
    pub remote_branch: Option<&'a Branch>,
}

impl LocalAndRemoteBranch<'_> {
    pub fn is_head_pointed(&self) -> bool {
        self.local_branch
            .or(self.remote_branch)
            .is_some_and(|branch| branch.is_head_pointed)
    }
}

/// The remote branch shown with a local branch: its upstream or push target, or without an upstream a same-named branch on any remote, origin first.
fn find_remote_branch<'a>(
    local_branch: &Branch,
    remote_branches: &[&'a Branch],
) -> Option<&'a Branch> {
    let tracked = [&local_branch.upstream, &local_branch.push_target]
        .into_iter()
        .flatten()
        .find_map(|name| remote_branches.iter().find(|branch| &branch.name == name));
    if tracked.is_some() || local_branch.upstream.is_some() {
        return tracked.copied();
    }
    let origin_name = format!("origin/{}", local_branch.name);
    remote_branches
        .iter()
        .find(|branch| branch.name == origin_name)
        .or_else(|| {
            remote_branches
                .iter()
                .find(|branch| parse_remote(&branch.name).branch == local_branch.name)
        })
        .copied()
}

/// Pairs each local branch with its remote branch among branches at one tip; unpaired remote branches stand alone, the head-pointed pair first.
pub fn to_local_and_remote_pairs(branches: &[Branch]) -> Vec<LocalAndRemoteBranch<'_>> {
    let mut unpaired_remote_branches: Vec<&Branch> = branches
        .iter()
        .filter(|branch| branch.is_remote())
        .collect();
    let mut pairs: Vec<LocalAndRemoteBranch> = branches
        .iter()
        .filter(|branch| branch.is_local())
        .map(|local_branch| {
            let remote_branch = find_remote_branch(local_branch, &unpaired_remote_branches);
            if let Some(paired) = remote_branch {
                unpaired_remote_branches.retain(|branch| !std::ptr::eq(*branch, paired));
            }
            LocalAndRemoteBranch {
                local_branch: Some(local_branch),
                remote_branch,
            }
        })
        .collect();
    pairs.extend(
        unpaired_remote_branches
            .into_iter()
            .map(|remote_branch| LocalAndRemoteBranch {
                local_branch: None,
                remote_branch: Some(remote_branch),
            }),
    );
    // Stable: keeps the order otherwise.
    pairs.sort_by_key(|pair| !pair.is_head_pointed());
    pairs
}

#[cfg(test)]
pub(crate) mod tests;
