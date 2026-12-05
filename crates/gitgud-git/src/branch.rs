//! Local and remote branches (`git for-each-ref refs/heads refs/remotes`).

use crate::{Error, Git, Result};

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
    parse_branches(&output)
}

/// Parses `for-each-ref` lines in [`FORMAT`]; symbolic refs are left out.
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

/// The remote branch shown with a local branch: its upstream only, or without one a same-named branch on any remote, origin first.
fn find_remote_branch<'a>(
    local_branch: &Branch,
    remote_branches: &[&'a Branch],
) -> Option<&'a Branch> {
    if let Some(upstream) = &local_branch.upstream {
        return remote_branches
            .iter()
            .find(|branch| &branch.name == upstream)
            .copied();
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
pub(crate) mod tests {
    use super::*;

    /// A repo with one commit on `main`, git configured to commit without the user's config.
    pub(crate) fn test_repo() -> (tempfile::TempDir, Git) {
        let dir = tempfile::tempdir().unwrap();
        let git = Git::new(dir.path());
        git.run(&["init", "-q", "-b", "main"]).unwrap();
        commit(&git, "first");
        (dir, git)
    }

    pub(crate) fn commit(git: &Git, message: &str) {
        git.run(&[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.com",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            message,
        ])
        .unwrap();
    }

    fn local_branch(name: &str, upstream: Option<&str>, is_head_pointed: bool) -> Branch {
        Branch {
            name: name.into(),
            upstream: upstream.map(Into::into),
            tip_sha: "abc".into(),
            branch_type: BranchType::Local,
            ref_name: format!("refs/heads/{name}"),
            is_head_pointed,
        }
    }

    fn remote_branch(name: &str) -> Branch {
        Branch {
            name: name.into(),
            upstream: None,
            tip_sha: "abc".into(),
            branch_type: BranchType::Remote,
            ref_name: format!("refs/remotes/{name}"),
            is_head_pointed: false,
        }
    }

    fn names(branches: &[Branch]) -> Vec<(Option<&str>, Option<&str>)> {
        to_local_and_remote_pairs(branches)
            .into_iter()
            .map(|pair| {
                (
                    pair.local_branch.map(|branch| branch.name.as_str()),
                    pair.remote_branch.map(|branch| branch.name.as_str()),
                )
            })
            .collect()
    }

    #[test]
    fn pairs_a_local_branch_with_its_upstream_on_any_remote() {
        let branches = [
            local_branch("feature", Some("fork/feature"), false),
            remote_branch("fork/feature"),
        ];
        assert_eq!(names(&branches), [(Some("feature"), Some("fork/feature"))]);
    }

    #[test]
    fn pairs_a_local_branch_without_upstream_with_the_same_name_on_origin() {
        let branches = [
            remote_branch("origin/main"),
            local_branch("main", None, false),
        ];
        assert_eq!(names(&branches), [(Some("main"), Some("origin/main"))]);
    }

    #[test]
    fn prefers_the_upstream_the_other_remote_branch_keeping_its_own_chip() {
        let branches = [
            remote_branch("origin/feature"),
            remote_branch("fork/feature"),
            local_branch("feature", Some("fork/feature"), false),
        ];
        assert_eq!(
            names(&branches),
            [
                (Some("feature"), Some("fork/feature")),
                (None, Some("origin/feature"))
            ]
        );
    }

    #[test]
    fn leaves_a_same_named_remote_branch_its_own_chip_when_the_upstream_points_elsewhere() {
        let branches = [
            local_branch("feature", Some("upstream/new-pr"), false),
            remote_branch("fork/feature"),
        ];
        assert_eq!(
            names(&branches),
            [(Some("feature"), None), (None, Some("fork/feature"))]
        );
    }

    #[test]
    fn pairs_a_local_branch_without_upstream_with_the_same_name_on_another_remote() {
        let branches = [
            local_branch("feature", None, false),
            remote_branch("fork/feature"),
        ];
        assert_eq!(names(&branches), [(Some("feature"), Some("fork/feature"))]);
    }

    #[test]
    fn puts_the_head_pointed_pair_first() {
        let branches = [
            local_branch("a", None, false),
            local_branch("b", None, true),
        ];
        assert_eq!(names(&branches), [(Some("b"), None), (Some("a"), None)]);
    }

    fn remote_names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn default_upstream_remote_picks_the_remote_already_holding_the_branch() {
        let remotes = remote_names(&["fork", "origin"]);
        let remote_branches = [remote_branch("origin/feature")];
        assert_eq!(
            default_upstream_remote(&remotes, "feature", &remote_branches),
            Some("origin")
        );
    }

    #[test]
    fn default_upstream_remote_else_origin_not_the_first_remote() {
        let remotes = remote_names(&["fork", "origin"]);
        assert_eq!(
            default_upstream_remote(&remotes, "feature", &[]),
            Some("origin")
        );
    }

    #[test]
    fn default_upstream_remote_else_the_first_remote() {
        let remotes = remote_names(&["fork", "upstream"]);
        assert_eq!(
            default_upstream_remote(&remotes, "feature", &[]),
            Some("fork")
        );
    }

    #[test]
    fn upstream_and_local_branch_lookups() {
        let feature = local_branch("feature", Some("fork/feature"), false);
        let main = local_branch("main", None, false);
        assert_eq!(upstream_of(&feature), "fork/feature");
        assert_eq!(upstream_of(&main), "origin/main");
        assert_eq!(remote_ref_of(&remote_branch("fork/x")), "fork/x");

        let branches = [feature.clone(), main.clone()];
        assert_eq!(
            local_branch_of(&remote_branch("fork/feature"), &branches),
            Some(&feature)
        );
        assert_eq!(
            local_branch_of(&remote_branch("fork/main"), &branches),
            Some(&main)
        );
        assert_eq!(normalized_branch_name("origin/main"), "main");
        assert_eq!(
            parse_remote("origin/feature/x"),
            RemoteAndBranch {
                remote: "origin".into(),
                branch: "feature/x".into()
            }
        );
    }

    #[test]
    fn parses_for_each_ref_and_marks_the_branch_origin_head_points_to() {
        let output = "refs/heads/main\0main\0origin/main\0aaa\0\0*\n\
                      refs/remotes/origin/HEAD\0origin\0\0bbb\0refs/remotes/origin/main\0 \n\
                      refs/remotes/origin/main\0origin/main\0\0bbb\0\0 \n";
        let branches = parse_branches(output).unwrap();
        assert_eq!(branches.len(), 2);
        assert_eq!(branches[0], {
            let mut main = local_branch("main", Some("origin/main"), true);
            main.tip_sha = "aaa".into();
            main
        });
        assert!(branches[1].is_remote() && branches[1].is_head_pointed);
    }

    #[test]
    fn reads_branches_and_detached_head_from_git() {
        let (_dir, git) = test_repo();
        git.run(&["branch", "feature"]).unwrap();
        let branches = branches(&git).unwrap();
        let names: Vec<_> = branches
            .iter()
            .map(|branch| (branch.name.as_str(), branch.is_head_pointed))
            .collect();
        assert_eq!(names, [("feature", false), ("main", true)]);
        assert_eq!(detached_head_sha(&git).unwrap(), None);

        git.run(&["checkout", "-q", "--detach"]).unwrap();
        assert_eq!(
            detached_head_sha(&git).unwrap().as_deref(),
            Some(branches[1].tip_sha.as_str())
        );
    }
}
