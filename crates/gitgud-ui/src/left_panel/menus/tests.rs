use super::*;
use gitgud_git::branch::BranchType;
use gitgud_git::remote::Remote;

fn branch(name: &str, branch_type: BranchType, upstream: Option<&str>) -> Branch {
    Branch {
        name: name.into(),
        upstream: upstream.map(Into::into),
        tip_sha: "abc".into(),
        branch_type,
        ref_name: String::new(),
        is_head_pointed: false,
    }
}

fn worktree(path: &str, branch_name: &str, is_main: bool) -> Worktree {
    Worktree {
        path: path.into(),
        head_sha: "abc".into(),
        branch_name: Some(branch_name.into()),
        is_detached: false,
        is_main,
        is_locked: false,
        lock_reason: None,
    }
}

fn repo() -> Repo {
    let mut repo = Repo::new("/repo");
    repo.update_data(|data| {
        data.remotes = vec![Remote {
            name: "origin".into(),
            url: "git@github.com:user/repo.git".into(),
        }];
        data.branches = vec![
            Branch {
                is_head_pointed: true,
                ..branch("main", BranchType::Local, Some("origin/main"))
            },
            branch("feature", BranchType::Local, None),
            branch("origin/main", BranchType::Remote, None),
            branch("origin/new", BranchType::Remote, None),
        ];
        data.worktrees = vec![
            worktree("/repo", "main", true),
            worktree("/repo-wt", "wt", false),
        ];
    });
    repo
}

fn labels(entries: &[Entry]) -> Vec<String> {
    entries
        .iter()
        .map(|entry| match entry {
            Entry::Item { label, .. } | Entry::Submenu(label, _) => label.clone(),
            Entry::Separator => "-".into(),
        })
        .collect()
}

fn command_of<'a>(entries: &'a [Entry], wanted_label: &str) -> &'a Command {
    entries
        .iter()
        .find_map(|entry| match entry {
            Entry::Item { label, command, .. } if label == wanted_label => Some(command),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no {wanted_label} in {:?}", labels(entries)))
}

fn strings(args: &[&str]) -> Vec<String> {
    args.iter().map(|arg| arg.to_string()).collect()
}

#[test]
fn drops_separators_at_the_ends_and_doubled() {
    let copy = || item("Copy", Command::Copy("x".into()));
    let tidy = tidy_separators(vec![
        Entry::Separator,
        copy(),
        Entry::Separator,
        Entry::Separator,
        copy(),
        Entry::Separator,
    ]);
    assert_eq!(labels(&tidy), ["Copy", "-", "Copy"]);
}

#[test]
fn pulls_the_head_branch_and_fetches_into_another() {
    let repo = repo();
    let main = branch_entries(&repo.data().branches[0], &repo);
    assert_eq!(
        command_of(&main, "Pull origin/main (fast-forward)"),
        &Command::Git(
            strings(&["pull", "--ff-only", "origin", "main"]),
            Refresh::All
        )
    );
    let remote_main = branch_entries(&repo.data().branches[2], &repo);
    assert_eq!(
        command_of(&remote_main, "Pull origin/main (fast-forward)"),
        &Command::Git(
            strings(&["pull", "--ff-only", "origin", "main"]),
            Refresh::All
        )
    );
}

#[test]
fn pushes_a_branch_without_upstream_setting_it() {
    let repo = repo();
    let feature = branch_entries(&repo.data().branches[1], &repo);
    assert_eq!(
        command_of(&feature, "Push to origin/feature"),
        &Command::Git(
            strings(&["push", "--set-upstream", "origin", "feature:feature"]),
            Refresh::LogsAndBranches
        )
    );
}

#[test]
fn checks_out_a_remote_branch_as_a_tracking_branch() {
    let repo = repo();
    let new = branch_entries(&repo.data().branches[3], &repo);
    assert_eq!(
        command_of(&new, "Checkout new"),
        &Command::Git(
            strings(&["checkout", "--track", "origin/new"]),
            Refresh::All
        )
    );
    assert!(!labels(&new).contains(&"Rename origin/new".to_string()));
}

#[test]
fn deleting_a_local_branch_asks_offering_to_force() {
    let repo = repo();
    let feature = branch_entries(&repo.data().branches[1], &repo);
    let Command::Confirm(confirmation) = command_of(&feature, "Delete feature") else {
        panic!("no confirmation");
    };
    assert_eq!(
        confirmation.choices[1],
        (
            "Force delete".to_string(),
            Command::Git(
                strings(&["branch", "-D", "feature"]),
                Refresh::LogsAndBranches
            )
        )
    );
}

#[test]
fn removing_the_current_worktree_leaves_it_first() {
    let mut repo = repo();
    repo.active_worktree_path = Some("/repo-wt".into());
    let entries = tidy_separators(worktree_entries(&repo.data().worktrees[1].clone(), &repo));
    assert!(!labels(&entries).contains(&"Switch to this worktree".to_string()));
    let Command::Confirm(confirmation) = command_of(&entries, "Remove this worktree") else {
        panic!("no confirmation");
    };
    assert_eq!(
        confirmation.choices[0].1,
        Command::Steps(vec![
            Command::Act(Action::SwitchWorktree("/repo".into())),
            Command::Git(strings(&["worktree", "remove", "/repo-wt"]), Refresh::All),
        ])
    );
}

#[test]
fn the_main_worktree_cant_be_removed() {
    let repo = repo();
    let entries = tidy_separators(worktree_entries(&repo.data().worktrees[0].clone(), &repo));
    assert_eq!(labels(&entries), ["Copy path", "Prune worktrees"]);
}

#[test]
fn opens_the_remotes_web_page() {
    let repo = repo();
    let entries = remote_entries("origin", &repo);
    assert_eq!(
        command_of(&entries, "Open origin"),
        &Command::OpenUrl("https://github.com/user/repo".into())
    );
}
