//! The context menus of branches and remotes.

use super::*;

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

pub(super) fn branch_entries(branch: &Branch, repo: &Repo) -> Vec<Entry> {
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

    let pull_label = format!(
        "Pull {}/{} (fast-forward)",
        pair.remote_name, pair.remote_branch_name
    );
    let pull = match &locked_by {
        Some(reason) => disabled_item(pull_label, reason.clone()),
        None if is_head => item(
            pull_label,
            git(
                &[
                    "pull",
                    "--ff-only",
                    &pair.remote_name,
                    &pair.remote_branch_name,
                ],
                Refresh::All,
            ),
        ),
        None => item(
            pull_label,
            git(
                &[
                    "fetch",
                    &pair.remote_name,
                    &format!("{}:{}", pair.remote_branch_name, pair.local_branch_name),
                ],
                Refresh::LogsAndBranches,
            ),
        ),
    };
    let mut entries = vec![pull];
    if branch.is_local() {
        let refspec = format!("{name}:{}", pair.remote_branch_name);
        let push = match &branch.upstream {
            Some(_) => git(
                &["push", &pair.remote_name, &refspec],
                Refresh::LogsAndBranches,
            ),
            None => git(
                &["push", "--set-upstream", &pair.remote_name, &refspec],
                Refresh::LogsAndBranches,
            ),
        };
        entries.push(item(
            format!("Push to {}/{}", pair.remote_name, pair.remote_branch_name),
            push,
        ));
        entries.push(item(
            "Set upstream",
            Command::Open(DialogRequest::SetUpstream(name.to_string())),
        ));
    }

    entries.extend([
        Entry::Separator,
        item(
            format!("Merge {name} into {head}"),
            git(&["merge", name], Refresh::All),
        ),
        item(
            format!("Rebase {head} onto {name}"),
            git(&["rebase", name], Refresh::All),
        ),
        item(
            format!("Interactive rebase {head} onto {name}"),
            Command::Open(DialogRequest::InteractiveRebase(name.to_string())),
        ),
        Entry::Separator,
        checkout_entry(branch, &pair, other_worktree_path.as_deref()),
        Entry::Separator,
        item(
            "Create branch here",
            prompt(
                "New branch name".into(),
                "",
                &["checkout", "-b", "{}", &branch.tip_sha],
                Refresh::All,
            ),
        ),
        item(
            "Create worktree here",
            Command::Open(DialogRequest::CreateWorktree(Some(name.to_string()))),
        ),
        reset_entry(head, name),
        Entry::Separator,
    ]);

    if branch.is_local() {
        entries.push(item(
            format!("Rename {name}"),
            prompt(
                format!("New name for {name}"),
                name,
                &["branch", "-m", name, "{}"],
                Refresh::LogsAndBranches,
            ),
        ));
    }
    entries.push(delete_branch_entry(branch, &pair, locked_by));
    entries.extend([
        Entry::Separator,
        item("Copy branch name", Command::Copy(name.to_string())),
        item("Copy commit SHA", Command::Copy(branch.tip_sha.clone())),
        Entry::Separator,
        item(
            "Create tag here",
            prompt(
                "New tag name".into(),
                "",
                &["tag", "{}", &branch.tip_sha],
                Refresh::LogsAndBranches,
            ),
        ),
    ]);
    entries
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

pub(super) fn delete_branch_entry(
    branch: &Branch,
    pair: &TrackingPair,
    locked_by: Option<String>,
) -> Entry {
    let name = branch.name.as_str();
    let label = format!("Delete {name}");
    if branch.is_remote() {
        return item(
            label,
            confirm(
                format!("Delete {name}?"),
                "The branch is deleted on the server.",
                vec![
                    (
                        "Delete on the server",
                        git(
                            &[
                                "push",
                                &pair.remote_name,
                                "--delete",
                                &pair.remote_branch_name,
                            ],
                            Refresh::LogsAndBranches,
                        ),
                    ),
                    (
                        "Remove the local copy only",
                        git(&["branch", "-d", "-r", name], Refresh::LogsAndBranches),
                    ),
                ],
            ),
        );
    }
    if let Some(reason) = locked_by {
        return disabled_item(label, reason);
    }
    item(
        label,
        confirm(
            format!("Delete {name}?"),
            "Force-deleting loses the commits only this branch reaches.",
            vec![
                (
                    "Delete",
                    git(&["branch", "-d", name], Refresh::LogsAndBranches),
                ),
                (
                    "Force delete",
                    git(&["branch", "-D", name], Refresh::LogsAndBranches),
                ),
            ],
        ),
    )
}
