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
mod tests {
    use super::*;
    use crate::branch::tests::test_repo;

    fn worktree(path: &str, branch_name: Option<&str>, is_main: bool) -> Worktree {
        Worktree {
            path: path.into(),
            head_sha: "abc".into(),
            branch_name: branch_name.map(Into::into),
            is_detached: branch_name.is_none(),
            is_main,
            is_locked: false,
            lock_reason: None,
        }
    }

    fn sample_worktrees() -> Vec<Worktree> {
        vec![
            worktree("/repo", Some("main"), true),
            worktree("/repo-feature", Some("feature"), false),
            worktree("/repo-detached", None, false),
        ]
    }

    #[test]
    fn without_trailing_slash_drops_the_trailing_separators_but_keeps_a_root() {
        assert_eq!(without_trailing_slash("/repo//"), "/repo");
        assert_eq!(without_trailing_slash("C:\\repo\\"), "C:\\repo");
        assert_eq!(without_trailing_slash("/"), "/");
    }

    #[test]
    fn main_worktree_of_a_linked_worktree() {
        assert_eq!(
            main_worktree_of("/repo/.git", "/repo-feature"),
            Some("/repo")
        );
    }

    #[test]
    fn main_worktree_of_the_main_worktree_or_a_bare_repository_is_none() {
        assert_eq!(main_worktree_of("/repo/.git", "/repo"), None);
        assert_eq!(main_worktree_of("/bare.git", "/x"), None);
    }

    #[test]
    fn branches_checked_out_elsewhere_lists_the_branches_of_the_other_worktrees() {
        let worktrees = sample_worktrees();
        assert_eq!(
            branches_checked_out_elsewhere(&worktrees, Some("/repo-feature")),
            HashMap::from([("main".into(), "/repo".into())])
        );
        assert_eq!(
            branches_checked_out_elsewhere(&worktrees, Some("/repo")),
            HashMap::from([("feature".into(), "/repo-feature".into())])
        );
    }

    #[test]
    fn worktree_name_is_the_folder_name() {
        assert_eq!(
            worktree_name("/home/me/gitgud-disjoint-trees/"),
            "gitgud-disjoint-trees"
        );
    }

    #[test]
    fn parses_porcelain_blocks() {
        let output = "worktree /repo\nHEAD aaa\nbranch refs/heads/main\n\n\
                      worktree /repo-x/\nHEAD bbb\ndetached\nlocked\n\n\
                      worktree /repo-y\nHEAD ccc\nbranch refs/heads/feature/y\nlocked on a usb stick\n";
        assert_eq!(
            parse_worktrees(output),
            [
                Worktree {
                    head_sha: "aaa".into(),
                    ..worktree("/repo", Some("main"), true)
                },
                Worktree {
                    head_sha: "bbb".into(),
                    is_locked: true,
                    ..worktree("/repo-x", None, false)
                },
                Worktree {
                    head_sha: "ccc".into(),
                    is_locked: true,
                    lock_reason: Some("on a usb stick".into()),
                    ..worktree("/repo-y", Some("feature/y"), false)
                },
            ]
        );
    }

    #[test]
    fn reads_worktrees_from_git() {
        let (dir, git) = test_repo();
        let linked_path = dir.path().join("linked");
        git.run(&[
            "worktree",
            "add",
            "-q",
            "-b",
            "feature",
            linked_path.to_str().unwrap(),
        ])
        .unwrap();

        let worktrees = worktrees(&git).unwrap();
        assert_eq!(worktrees.len(), 2);
        assert!(worktrees[0].is_main);
        assert_eq!(worktrees[0].branch_name.as_deref(), Some("main"));
        assert_eq!(worktrees[1].branch_name.as_deref(), Some("feature"));
        assert_eq!(worktree_name(&worktrees[1].path), "linked");
        assert_eq!(worktrees[0].head_sha, worktrees[1].head_sha);
    }
}
