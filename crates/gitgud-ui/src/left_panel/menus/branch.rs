//! The context menus of branches and remotes.

use super::*;
use gitgud_git::log::is_ancestor;

/// Origin, else the first remote.
pub(super) fn default_remote(repo: &Repo) -> Option<&str> {
    let remotes = &repo.data().remotes;
    remotes
        .iter()
        .find(|remote| remote.name == "origin")
        .or(remotes.first())
        .map(|remote| remote.name.as_str())
}

pub(super) fn remote_entries(remote_name: &str, repo: &Repo) -> Vec<Entry> {
    let web_url = repo
        .data()
        .remotes
        .iter()
        .find(|remote| remote.name == remote_name)
        .and_then(|remote| remote_web_url(&remote.url));
    let open = match web_url {
        Some(url) => item(format!("Open {remote_name}"), Command::OpenUrl(url)),
        None => disabled_item(format!("Open {remote_name}"), "No web page known"),
    };
    vec![
        item(
            format!("Fetch {remote_name}"),
            git(&["fetch", "--prune", remote_name], Refresh::LogsAndBranches),
        ),
        item(
            format!("Edit {remote_name}"),
            Command::Open(DialogRequest::EditRemote(remote_name.to_string())),
        ),
        open,
        Entry::Separator,
        item(
            format!("Remove {remote_name}"),
            confirm(
                format!("Remove {remote_name}?"),
                "Its remote-tracking branches go too, and local branches stop tracking it. \
                 Nothing is deleted on the server.",
                vec![(
                    "Remove",
                    git(&["remote", "remove", remote_name], Refresh::LogsAndBranches),
                )],
            ),
        ),
    ]
}

/// A local branch and its upstream, whichever of the two is given.
pub(super) struct TrackingPair {
    remote_name: String,
    remote_branch_name: String,
    local_branch_name: String,
    has_local_branch: bool,
}

pub(super) fn tracking_pair(branch: &Branch, repo: &Repo) -> TrackingPair {
    if branch.is_local() {
        let upstream = branch.upstream.as_deref().map(parse_remote);
        return TrackingPair {
            remote_name: upstream.as_ref().map_or_else(
                || default_remote(repo).unwrap_or("origin").to_string(),
                |upstream| upstream.remote.clone(),
            ),
            remote_branch_name: upstream
                .map_or_else(|| branch.name.clone(), |upstream| upstream.branch),
            local_branch_name: branch.name.clone(),
            has_local_branch: true,
        };
    }
    let remote = parse_remote(&branch.name);
    let local_branch = local_branch_of(branch, &repo.data().branches);
    TrackingPair {
        local_branch_name: local_branch
            .map_or_else(|| remote.branch.clone(), |local| local.name.clone()),
        has_local_branch: local_branch.is_some(),
        remote_name: remote.remote,
        remote_branch_name: remote.branch,
    }
}

pub(super) fn branch_entries(
    branch: &Branch,
    repo: &Repo,
    counts_by_branch_name: &HashMap<String, AheadBehind>,
) -> Vec<Entry> {
    let name = branch.name.as_str();
    let head = repo
        .head_branch()
        .map_or("HEAD", |head_branch| head_branch.name.as_str());
    let pair = tracking_pair(branch, repo);
    let other_worktree_path = repo.other_worktree_of(&pair.local_branch_name);
    let locked_by = other_worktree_path
        .as_deref()
        .map(|path| format!("Checked out in worktree {}", worktree_name(path)));
    let is_head = repo.head_branch().is_some_and(|head_branch| {
        pair.has_local_branch && head_branch.name == pair.local_branch_name
    });

    let counts = pair
        .has_local_branch
        .then(|| counts_by_branch_name.get(&pair.local_branch_name).copied())
        .flatten();
    let mut entries = pull_and_push_entries(branch, &pair, is_head, locked_by.clone(), counts);
    entries.extend([
        Entry::Separator,
        merge_item(
            format!("Merge {name} into {head}"),
            git(&["merge", name], Refresh::All),
            &branch.tip_sha,
        ),
        merge_item(
            format!("Rebase {head} onto {name}"),
            git(&["rebase", name], Refresh::All),
            &branch.tip_sha,
        ),
        item(
            format!("Interactive rebase {head} onto {name}"),
            Command::Open(DialogRequest::InteractiveRebase(name.to_string())),
        ),
        Entry::Separator,
        checkout_entry(branch, &pair, other_worktree_path.as_deref()),
        Entry::Separator,
        shortcut_item(
            "Create branch here",
            prompt(
                "New branch name".into(),
                "",
                &["checkout", "-b", "{}", &branch.tip_sha],
                Refresh::All,
            ),
            crate::menu::letter(Key::B),
        ),
        item(
            "Create worktree here",
            Command::Open(DialogRequest::CreateWorktree(Some(name.to_string()))),
        ),
        reset_entry(head, name),
        Entry::Separator,
    ]);

    if branch.is_local() {
        entries.push(shortcut_item(
            format!("Rename {name}"),
            prompt(
                format!("New name for {name}"),
                name,
                &["branch", "-m", name, "{}"],
                Refresh::LogsAndBranches,
            ),
            crate::menu::RENAME,
        ));
    }
    let is_merged = is_merged_for_delete(branch, repo);
    entries.push(delete_branch_entry(branch, &pair, locked_by, is_merged));
    entries.extend([
        Entry::Separator,
        shortcut_item(
            "Copy branch name",
            Command::Copy(name.to_string()),
            crate::menu::COPY,
        ),
        item("Copy commit SHA", Command::Copy(branch.tip_sha.clone())),
        Entry::Separator,
        shortcut_item(
            "Create tag here",
            prompt(
                "New tag name".into(),
                "",
                &["tag", "{}", &branch.tip_sha],
                Refresh::LogsAndBranches,
            ),
            crate::menu::letter(Key::T),
        ),
    ]);
    entries
}

/// Pull and push, saying how many commits they move and disabled when there's none; a branch without upstream
/// can only be pushed, and a diverged one is pulled by a rebase or a merge.
fn pull_and_push_entries(
    branch: &Branch,
    pair: &TrackingPair,
    is_head: bool,
    locked_by: Option<String>,
    counts: Option<AheadBehind>,
) -> Vec<Entry> {
    let (remote_name, remote_branch_name) = (&pair.remote_name, &pair.remote_branch_name);
    let local_branch_name = pair.local_branch_name.as_str();
    let upstream = format!("{remote_name}/{remote_branch_name}");
    let has_no_upstream = branch.is_local() && branch.upstream.is_none();

    let fast_forward = if is_head {
        git(
            &["pull", "--ff-only", remote_name, remote_branch_name],
            Refresh::All,
        )
    } else {
        git(
            &[
                "fetch",
                remote_name,
                &format!("{remote_branch_name}:{local_branch_name}"),
            ],
            Refresh::LogsAndBranches,
        )
    };
    let pull = match (&locked_by, counts) {
        _ if has_no_upstream => {
            disabled_item("Pull", format!("{local_branch_name} has no upstream"))
        }
        (Some(reason), _) => disabled_item(format!("Pull {upstream}"), reason.clone()),
        (None, None) => item(format!("Pull {upstream} (fast-forward)"), fast_forward),
        (None, Some(counts)) if counts.behind == 0 => disabled_item(
            format!("Pull ({local_branch_name} up to date)"),
            format!("{upstream} has no commit {local_branch_name} lacks"),
        ),
        (None, Some(counts)) if counts.ahead == 0 => item(
            format!("Pull {} from {upstream}", commit_count(counts.behind)),
            fast_forward,
        ),
        (None, Some(counts)) => {
            let merge = git(&["merge", &upstream], Refresh::All);
            let merge = if is_head {
                merge
            } else {
                Command::Steps(vec![
                    git(&["checkout", local_branch_name], Refresh::All),
                    merge,
                ])
            };
            Entry::Submenu(
                format!(
                    "Pull {} from {upstream} (diverged)",
                    commit_count(counts.behind)
                ),
                vec![
                    item(
                        format!(
                            "Rebase {} of {local_branch_name} onto {upstream}",
                            commit_count(counts.ahead)
                        ),
                        git(
                            &["rebase", "--autostash", &upstream, local_branch_name],
                            Refresh::All,
                        ),
                    ),
                    item(format!("Merge {upstream} into {local_branch_name}"), merge),
                ],
            )
        }
    };
    let mut entries = vec![pull];
    if !branch.is_local() {
        return entries;
    }

    let refspec = format!("{local_branch_name}:{remote_branch_name}");
    // Rejected unless it's a fast-forward: the behind remote dialog then offers to pull or force push.
    let push = git(&["push", remote_name, &refspec], Refresh::LogsAndBranches);
    entries.push(match counts {
        _ if has_no_upstream => item(
            format!("Push to {upstream}"),
            git(
                &["push", "--set-upstream", remote_name, &refspec],
                Refresh::LogsAndBranches,
            ),
        ),
        None => item(format!("Push to {upstream}"), push),
        Some(counts) if counts.ahead > 0 => item(
            format!("Push {} to {upstream}", commit_count(counts.ahead)),
            push,
        ),
        Some(counts) if counts.behind > 0 => item(
            format!(
                "Force push to {upstream} (drops {})",
                commit_count(counts.behind)
            ),
            push,
        ),
        Some(_) => disabled_item(
            format!("Push ({upstream} up to date)"),
            format!("{local_branch_name} has no commit {upstream} lacks"),
        ),
    });
    entries.push(item(
        "Set upstream",
        Command::Open(DialogRequest::SetUpstream(local_branch_name.to_string())),
    ));
    entries
}

/// "1 commit", "3 commits".
fn commit_count(count: u32) -> String {
    if count == 1 {
        "1 commit".into()
    } else {
        format!("{count} commits")
    }
}

/// Checks out the local branch, switching to the worktree holding it; a remote branch without a local one gets a
/// tracking branch.
pub(super) fn checkout_entry(
    branch: &Branch,
    pair: &TrackingPair,
    other_worktree_path: Option<&str>,
) -> Entry {
    if let Some(path) = other_worktree_path {
        return item(
            format!("Switch to worktree {}", worktree_name(path)),
            Command::Act(Action::SwitchWorktree(path.into())),
        );
    }
    let local_branch_name = pair.local_branch_name.as_str();
    let command = if pair.has_local_branch {
        git(&["checkout", local_branch_name], Refresh::All)
    } else {
        git(&["checkout", "--track", &branch.name], Refresh::All)
    };
    item(format!("Checkout {local_branch_name}"), command)
}

pub(super) fn reset_entry(head: &str, target: &str) -> Entry {
    let reset = |mode: &str| git(&["reset", &format!("--{mode}"), target], Refresh::All);
    Entry::Submenu(
        format!("Reset {head} to {target}"),
        vec![
            item("Soft: undo commits, keep changes staged", reset("soft")),
            item("Mixed: undo commits, keep changes in files", reset("mixed")),
            item(
                "Hard: discard the commits' changes",
                confirm(
                    format!("Reset {head} to {target}?"),
                    "The commits after it and the working tree's changes are discarded.",
                    vec![("Reset hard", reset("hard"))],
                ),
            ),
        ],
    )
}

/// Whether `git branch -d` accepts it: its tip in its upstream, else in HEAD, within the loaded log.
fn is_merged_for_delete(branch: &Branch, repo: &Repo) -> bool {
    let data = repo.data();
    let upstream_tip_sha = branch.upstream.as_deref().and_then(|upstream| {
        data.branches
            .iter()
            .find(|candidate| candidate.name == upstream)
            .map(|upstream_branch| upstream_branch.tip_sha.as_str())
    });
    upstream_tip_sha
        .or(repo.head_sha())
        .is_some_and(|target_sha| {
            target_sha == branch.tip_sha
                || is_ancestor(&branch.tip_sha, target_sha, &repo.indexed_log())
        })
}

pub(super) fn delete_branch_entry(
    branch: &Branch,
    pair: &TrackingPair,
    locked_by: Option<String>,
    is_merged: bool,
) -> Entry {
    let name = branch.name.as_str();
    let label = format!("Delete {name}");
    if branch.is_remote() {
        let delete_on_server = git(
            &[
                "push",
                &pair.remote_name,
                "--delete",
                &pair.remote_branch_name,
            ],
            Refresh::LogsAndBranches,
        );
        return item(
            label,
            confirm(
                format!("Delete {name}?"),
                "",
                vec![("Delete on the server", delete_on_server)],
            ),
        );
    }
    if let Some(reason) = locked_by {
        return disabled_item(label, reason);
    }
    let force_delete = (
        "Force delete",
        git(&["branch", "-D", name], Refresh::LogsAndBranches),
    );
    let (message, choices) = if is_merged {
        let delete = (
            "Delete",
            git(&["branch", "-d", name], Refresh::LogsAndBranches),
        );
        (
            "Force-deleting loses the commits only this branch reaches.",
            vec![delete, force_delete],
        )
    } else {
        (
            "It isn't merged: deleting it loses the commits only it reaches.",
            vec![force_delete],
        )
    };
    item(label, confirm(format!("Delete {name}?"), message, choices))
}
