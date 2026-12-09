//! The context menus of tags, stashes, worktrees and agents.

use super::*;

pub(super) fn tag_entries(tag: &LocalAndRemoteTag, repo: &Repo) -> Vec<Entry> {
    let name = tag.name.as_str();
    let head = repo
        .head_branch()
        .map_or("HEAD", |head_branch| head_branch.name.as_str());
    let remote_name = default_remote(repo);
    let mut entries = Vec::new();
    if let (Some(remote_name), None) = (remote_name, &tag.remote) {
        // Forced, so a remote tag moved locally follows.
        entries.push(item(
            format!("Push {name} to {remote_name}"),
            git(
                &[
                    "push",
                    remote_name,
                    "--force",
                    &format!("{}:refs/tags/{name}", tag.sha),
                ],
                Refresh::LogsAndBranches,
            ),
        ));
    }
    entries.extend([
        Entry::Separator,
        reset_entry(head, name),
        item(
            format!("Checkout commit of {name}"),
            git(&["checkout", &tag.sha], Refresh::All),
        ),
        item(
            "Create worktree here",
            Command::Open(DialogRequest::CreateWorktree(Some(name.to_string()))),
        ),
        Entry::Separator,
    ]);
    if tag.local.is_some() {
        entries.push(item(
            format!("Delete {name} locally"),
            git(&["tag", "-d", name], Refresh::LogsAndBranches),
        ));
    }
    if let (Some(remote_name), Some(_)) = (remote_name, &tag.remote) {
        entries.push(item(
            format!("Delete {name} from {remote_name}"),
            confirm(
                format!("Delete {name} from {remote_name}?"),
                "The tag is deleted on the server.",
                vec![(
                    "Delete",
                    git(
                        &[
                            "push",
                            remote_name,
                            "--delete",
                            &format!("refs/tags/{name}"),
                        ],
                        Refresh::LogsAndBranches,
                    ),
                )],
            ),
        ));
    }
    entries.extend([
        Entry::Separator,
        item("Copy tag name", Command::Copy(name.to_string())),
        item(
            format!("Annotate {name}"),
            prompt(
                format!("Annotation message for {name}"),
                "",
                &["tag", "-f", "-a", name, &tag.sha, "-m", "{}"],
                Refresh::LogsAndBranches,
            ),
        ),
    ]);
    entries
}

pub(super) fn stash_entries(stash: &Stash) -> Vec<Entry> {
    let stash_ref = stash.stash_ref.as_str();
    vec![
        shortcut_item(
            "Apply stash",
            git(&["stash", "apply", stash_ref], Refresh::All),
            crate::menu::letter(Key::A),
        ),
        shortcut_item(
            "Pop stash",
            git(&["stash", "pop", stash_ref], Refresh::All),
            crate::menu::letter(Key::P),
        ),
        Entry::Separator,
        item(
            "Drop stash",
            confirm(
                "Drop stash?".into(),
                &format!("\"{}\" is deleted.", stash.summary),
                vec![(
                    "Drop",
                    git(&["stash", "drop", stash_ref], Refresh::LogsAndBranches),
                )],
            ),
        ),
        Entry::Separator,
        shortcut_item(
            "Copy stash SHA",
            Command::Copy(stash.sha.clone()),
            crate::menu::COPY,
        ),
    ]
}

pub(super) fn worktree_entries(worktree: &Worktree, repo: &Repo) -> Vec<Entry> {
    let path = worktree.path.as_str();
    let mut entries = Vec::new();
    if !repo.is_current_worktree(Path::new(path)) {
        entries.push(item(
            "Switch to this worktree",
            Command::Act(Action::SwitchWorktree(path.into())),
        ));
    }
    if !worktree.is_main {
        // Git can't run from the folder it removes: leave it for the main worktree first.
        let leave = if repo.is_current_worktree(Path::new(path)) {
            vec![Command::Act(Action::SwitchWorktree(repo.id.clone()))]
        } else {
            Vec::new()
        };
        let remove = |force: bool| {
            let mut args = vec!["worktree", "remove"];
            if force {
                args.push("--force");
            }
            args.push(path);
            let mut steps = leave.clone();
            steps.push(git(&args, Refresh::All));
            Command::Steps(steps)
        };
        let (lock_label, lock_command) = if worktree.is_locked {
            ("Unlock this worktree", "unlock")
        } else {
            ("Lock this worktree", "lock")
        };
        entries.extend([
            Entry::Separator,
            item(
                "Remove this worktree",
                confirm(
                    format!("Remove worktree {}?", worktree_name(path)),
                    "Force removing discards its uncommitted changes.",
                    vec![("Remove", remove(false)), ("Force remove", remove(true))],
                ),
            ),
            Entry::Separator,
            item(
                lock_label,
                git(&["worktree", lock_command, path], Refresh::LogsAndBranches),
            ),
        ]);
    }
    entries.extend([
        Entry::Separator,
        item("Copy path", Command::Copy(path.to_string())),
        item(
            "Prune worktrees",
            git(&["worktree", "prune"], Refresh::LogsAndBranches),
        ),
    ]);
    entries
}

pub(super) fn agent_entries(session: &LlmSession, repo: &Repo) -> Vec<Entry> {
    let mut entries = Vec::new();
    if !repo.is_current_worktree(Path::new(&session.cwd)) {
        let worktree_paths: Vec<&str> = repo
            .data()
            .worktrees
            .iter()
            .map(|worktree| worktree.path.as_str())
            .collect();
        if let Some(path) = gitgud_core::agents::worktree_holding(&session.cwd, &worktree_paths)
            && !repo.is_current_worktree(Path::new(path))
        {
            entries.push(item(
                "Switch to its worktree",
                Command::Act(Action::SwitchWorktree(path.into())),
            ));
        }
    }
    if let Some(session_id) = &session.session_id {
        entries.push(item("Copy session id", Command::Copy(session_id.clone())));
    }
    entries.push(item("Copy path", Command::Copy(session.cwd.clone())));
    entries
}
