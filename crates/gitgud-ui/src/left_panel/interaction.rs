//! Keys, clicks and what they do to a row: select its commit, toggle it, check out, switch worktree.

use super::*;

pub(super) fn pressed_tree_key(ui: &Ui) -> Option<TreeKey> {
    let keys = [
        (Key::ArrowUp, TreeKey::Up),
        (Key::ArrowDown, TreeKey::Down),
        (Key::PageUp, TreeKey::PageUp),
        (Key::PageDown, TreeKey::PageDown),
        (Key::Home, TreeKey::Home),
        (Key::End, TreeKey::End),
        (Key::ArrowLeft, TreeKey::Left),
        (Key::ArrowRight, TreeKey::Right),
        (Key::Space, TreeKey::Space),
        (Key::Enter, TreeKey::Enter),
    ];
    ui.input_mut(|input| {
        keys.into_iter()
            .find(|(key, _)| input.consume_key(Modifiers::NONE, *key))
            .map(|(_, tree_key)| tree_key)
    })
}

/// Moves the focus or toggles a row; returns the interaction a key makes with the focused row.
pub(super) fn on_key(state: &mut LeftPanel, key: TreeKey) -> Option<(Interaction, String)> {
    let rows = tree::visible_rows(&state.tree, &state.collapsed_keys);
    let page_rows = (state.viewport_height / ROW_HEIGHT) as usize;
    let action = tree::key_action(
        &rows,
        state.focused_key.as_deref(),
        key,
        page_rows.saturating_sub(1),
        &state.collapsed_keys,
    );
    drop(rows);
    let focused_key = state.focused_key.clone();
    match action {
        KeyAction::Focus(key) => {
            state.focused_key = Some(key);
            state.scroll_to_focused_row = true;
            None
        }
        KeyAction::Toggle(key) => {
            toggle(&mut state.collapsed_keys, key);
            None
        }
        KeyAction::Click => focused_key.map(|key| (Interaction::Click, key)),
        KeyAction::DoubleClick => focused_key.map(|key| (Interaction::DoubleClick, key)),
        KeyAction::Nothing => None,
    }
}

pub(super) fn toggle(collapsed_keys: &mut HashSet<String>, key: String) {
    if !collapsed_keys.remove(&key) {
        collapsed_keys.insert(key);
    }
}

/// A click selects the row's commit, or toggles a row without one; a double click checks out a local branch or
/// switches to a worktree.
pub(super) fn act(
    state: &mut LeftPanel,
    view: &mut ViewContext,
    node: &Node,
    interaction: Interaction,
) {
    let Some(repo) = view.repos.current() else {
        return;
    };
    if interaction == Interaction::Toggle {
        toggle(&mut state.collapsed_keys, node.key.clone());
        return;
    }
    let sha = commit_sha(&node.item, repo);
    if let Item::Agent(session) = &node.item {
        let worktree_path = worktree_of(session, repo)
            .map_or_else(|| session.cwd.clone(), |worktree| worktree.path.clone());
        let ptys = view.ptys.list();
        let agent = Agent::of_session(session, node.label.clone(), worktree_path, &ptys);
        if interaction == Interaction::Click {
            view.toggle_agent(agent);
        } else {
            view.open_agent(agent);
        }
    } else if interaction == Interaction::Click && sha.is_some() {
        view.close_agent();
    }
    if interaction == Interaction::Click || node.is_expandable() {
        match sha {
            Some(sha) if interaction == Interaction::Click => {
                view.act(Action::SelectCommits(vec![sha]))
            }
            None if node.is_expandable() => toggle(&mut state.collapsed_keys, node.key.clone()),
            _ => {}
        }
        if interaction == Interaction::Click {
            return;
        }
    }

    match &node.item {
        Item::LocalBranch(branch) | Item::RemoteBranch(branch) => {
            checkout_branch(view, repo, branch, |name| {
                state.background.ahead_behind(name)
            })
        }
        Item::Worktree(worktree) | Item::AgentWorktree(worktree) => {
            switch_worktree(view, repo, &worktree.path)
        }
        Item::Agent(session) => {
            if let Some(worktree) = worktree_of(session, repo) {
                switch_worktree(view, repo, &worktree.path);
            }
        }
        _ => {}
    }
}

/// Checks out a local branch, or switches to the worktree holding it; a remote branch checks out its local one.
pub(crate) fn checkout_branch(
    view: &mut ViewContext,
    repo: &Repo,
    branch: &Branch,
    ahead_behind: impl Fn(&str) -> Option<AheadBehind>,
) {
    if !branch.is_local() {
        checkout_remote_branch(view, repo, branch, ahead_behind);
    } else if let Some(worktree_path) = repo.other_worktree_of(&branch.name) {
        view.act(Action::SwitchWorktree(worktree_path.into()));
    } else if !branch.is_head_pointed {
        view.git(&["checkout", &branch.name], Refresh::All);
    }
}

/// Checks out the local branch of a remote branch (tracking it, else of its name), creating it when there's none;
/// one tracking it that diverged asks first how to reconcile.
fn checkout_remote_branch(
    view: &mut ViewContext,
    repo: &Repo,
    remote_branch: &Branch,
    ahead_behind: impl Fn(&str) -> Option<AheadBehind>,
) {
    let Some(local_branch) = local_branch_of(remote_branch, &repo.data().branches) else {
        let branch_name = parse_remote(&remote_branch.name).branch;
        view.git(
            &[
                "checkout",
                "-b",
                &branch_name,
                "--track",
                &remote_branch.name,
            ],
            Refresh::All,
        );
        return;
    };
    let is_tracking = local_branch.upstream.as_deref() == Some(remote_branch.name.as_str());
    if let Some(worktree_path) = repo.other_worktree_of(&local_branch.name) {
        view.act(Action::SwitchWorktree(worktree_path.into()));
    } else if is_tracking
        && ahead_behind(&local_branch.name).is_some_and(|counts| counts.is_diverged())
    {
        view.open_dialog(Dialog::DivergedBranch(DivergedBranch::new(
            &local_branch.name,
            &remote_branch.name,
        )));
    } else if !local_branch.is_head_pointed {
        view.git(&["checkout", &local_branch.name], Refresh::All);
    }
}

pub(super) fn switch_worktree(view: &mut ViewContext, repo: &Repo, path: &str) {
    if !repo.is_current_worktree(Path::new(path)) {
        view.act(Action::SwitchWorktree(path.into()));
    }
}

pub(super) fn worktree_of<'a>(session: &LlmSession, repo: &'a Repo) -> Option<&'a Worktree> {
    let worktrees = &repo.data().worktrees;
    let paths: Vec<&str> = worktrees
        .iter()
        .map(|worktree| worktree.path.as_str())
        .collect();
    let path = worktree_holding(&session.cwd, &paths)?;
    worktrees.iter().find(|worktree| worktree.path == path)
}

/// The commit a row selects in the log.
pub(super) fn commit_sha(item: &Item, repo: &Repo) -> Option<String> {
    let sha = match item {
        Item::LocalBranch(branch) | Item::RemoteBranch(branch) => &branch.tip_sha,
        Item::Tag(tag) => &tag.sha,
        // The log shows a stash as its index commit.
        Item::Stash(stash) => stash.index_sha()?,
        Item::Worktree(worktree) | Item::AgentWorktree(worktree) => &worktree.head_sha,
        Item::Agent(session) => &worktree_of(session, repo)?.head_sha,
        Item::Section(_) | Item::Folder | Item::Remote => return None,
    };
    (!sha.is_empty()).then(|| sha.to_string())
}
