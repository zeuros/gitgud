use super::*;
use gitgud_core::agents::Subagent;
use gitgud_core::agents::SubagentStatus;
use gitgud_git::branch::BranchType;

fn names_tree() -> Vec<Node> {
    path_tree(
        ["main", "feat/a", "feat/b", "fix/c"],
        "",
        |name| name.to_string(),
        |_| Item::Remote,
    )
}

fn listed(nodes: &[Node], collapsed_keys: &[&str]) -> Vec<String> {
    let collapsed = collapsed_keys.iter().map(|key| key.to_string()).collect();
    visible_rows(nodes, &collapsed)
        .iter()
        .map(|row| format!("{}:{}", row.depth, row.node.key))
        .collect()
}

fn branch(name: &str, branch_type: BranchType) -> Branch {
    Branch {
        name: name.into(),
        upstream: None,
        push_target: None,
        tip_sha: "abc".into(),
        branch_type,
        ref_name: String::new(),
        is_head_pointed: false,
    }
}

fn worktree(path: &str, branch_name: &str) -> Worktree {
    Worktree {
        path: path.into(),
        head_sha: "abc".into(),
        branch_name: Some(branch_name.into()),
        is_detached: false,
        is_main: false,
        is_locked: false,
        lock_reason: None,
    }
}

#[test]
fn lists_the_nodes_depth_first() {
    assert_eq!(
        listed(&names_tree(), &[]),
        [
            "0:main", "0:feat", "1:feat/a", "1:feat/b", "0:fix", "1:fix/c"
        ]
    );
}

#[test]
fn skips_the_children_of_a_collapsed_folder() {
    assert_eq!(
        listed(&names_tree(), &["feat"]),
        ["0:main", "0:feat", "0:fix", "1:fix/c"]
    );
}

#[test]
fn nests_branches_in_folders_by_their_name() {
    let tree = local_branch_tree(&[
        branch("main", BranchType::Local),
        branch("feat/x/a", BranchType::Local),
        branch("feat/b", BranchType::Local),
        branch("origin/main", BranchType::Remote),
    ]);
    assert_eq!(
        listed(&tree, &[]),
        [
            "0:local:main",
            "0:local:feat",
            "1:local:feat/x",
            "2:local:feat/x/a",
            "1:local:feat/b"
        ]
    );
    assert_eq!(tree[1].item, Item::Folder);
    assert!(
        matches!(&tree[1].children[1].item, Item::LocalBranch(branch) if branch.name == "feat/b")
    );
}

#[test]
fn gives_a_remote_without_fetched_branches_an_empty_folder() {
    let tree = remote_tree(
        &[branch("origin/main", BranchType::Remote)],
        &["fork".to_string(), "origin".to_string()],
    );
    let folders: Vec<_> = tree
        .iter()
        .map(|node| (node.key.as_str(), &node.item, node.children.len()))
        .collect();
    assert_eq!(
        folders,
        [
            ("remote:origin", &Item::Remote, 1),
            ("remote:fork", &Item::Remote, 0)
        ]
    );
}

#[test]
fn sorts_tags_newest_version_first() {
    let tag = |name: &str| LocalAndRemoteTag {
        name: name.into(),
        sha: "abc".into(),
        local: None,
        remote: None,
    };
    let tree = tag_tree(&[tag("v2.9.0"), tag("v2.10.0"), tag("v10.0.0")]);
    let labels: Vec<_> = tree.iter().map(|node| node.label.as_str()).collect();
    assert_eq!(labels, ["v10.0.0", "v2.10.0", "v2.9.0"]);
}

#[test]
fn compares_numbers_by_value() {
    assert_eq!(natural_cmp("v2", "v10"), Ordering::Less);
    assert_eq!(natural_cmp("a", "B"), Ordering::Less);
    assert_eq!(natural_cmp("v1.0", "v1.0"), Ordering::Equal);
    assert_eq!(natural_cmp("v1", "v1.0"), Ordering::Less);
}

#[test]
fn keeps_the_matching_rows_and_the_folders_leading_to_them() {
    let tree = sections(HashMap::from([(
        Section::LocalBranches,
        local_branch_tree(&[
            branch("main", BranchType::Local),
            branch("feat/login", BranchType::Local),
            branch("feat/logout", BranchType::Local),
        ]),
    )]));
    assert_eq!(
        listed(&filtered(&tree, " LOGIN "), &[]),
        [
            "0:section:Local",
            "1:local:feat",
            "2:local:feat/login",
            "0:section:Remote",
            "0:section:Tags",
            "0:section:Stashes",
            "0:section:Worktrees",
            "0:section:Agents",
        ]
    );
    assert_eq!(filtered(&tree, ""), tree);
}

#[test]
fn names_a_worktree_after_its_subagents_task() {
    let subagent = LlmSession {
        name: Some("Fix parser".into()),
        subagent: Some(Subagent {
            parent_session_id: "s".into(),
            status: SubagentStatus::Working,
            worktree_path: Some("/repo/.claude/worktrees/a".into()),
        }),
        ..LlmSession::default()
    };
    let rows = worktree_rows(
        &[
            worktree("/repo", "main"),
            worktree("/repo/.claude/worktrees/a", "worktree-a"),
        ],
        &[subagent],
    );
    let labels: Vec<_> = rows.iter().map(|node| node.label.as_str()).collect();
    assert_eq!(labels, ["main", "Fix parser"]);
}

#[test]
fn groups_agents_under_their_worktree_the_current_one_first() {
    let session = |cwd: &str, pid: u32| LlmSession {
        tool: "claude".into(),
        cwd: cwd.into(),
        pid: Some(pid),
        ..LlmSession::default()
    };
    let worktrees = [
        worktree("/repo", "main"),
        worktree("/repo/.claude/worktrees/a", "a"),
    ];
    let tree = agent_tree(
        &worktrees,
        "/repo/.claude/worktrees/a",
        &[
            session("/repo/src", 1),
            session("/repo/.claude/worktrees/a", 2),
            session("/elsewhere", 3),
        ],
        &[],
        |session| format!("pid {}", session.pid.unwrap_or_default()),
    );
    assert_eq!(
        listed(&tree, &[]),
        [
            "0:agents:/repo/.claude/worktrees/a",
            "1:agent:pid:2",
            "0:agents:/repo",
            "1:agent:pid:1",
        ]
    );
    assert_eq!(tree[1].children[0].label, "pid 1");
}

fn action(focused_key: Option<&str>, key: TreeKey, collapsed_keys: &[&str]) -> KeyAction {
    let tree = names_tree();
    let collapsed = collapsed_keys.iter().map(|key| key.to_string()).collect();
    key_action(
        &visible_rows(&tree, &collapsed),
        focused_key,
        key,
        2,
        &collapsed,
    )
}

fn focus(key: &str) -> KeyAction {
    KeyAction::Focus(key.into())
}

#[test]
fn moves_the_focus_up_and_down_staying_within_the_rows() {
    assert_eq!(action(Some("feat"), TreeKey::Down, &[]), focus("feat/a"));
    assert_eq!(action(Some("main"), TreeKey::Up, &[]), focus("main"));
    assert_eq!(action(Some("fix/c"), TreeKey::Down, &[]), focus("fix/c"));
}

#[test]
fn moves_by_pages_and_to_the_ends() {
    assert_eq!(
        action(Some("main"), TreeKey::PageDown, &[]),
        focus("feat/a")
    );
    assert_eq!(action(Some("feat/b"), TreeKey::Home, &[]), focus("main"));
    assert_eq!(action(Some("main"), TreeKey::End, &[]), focus("fix/c"));
}

#[test]
fn moving_skips_the_children_of_a_collapsed_folder() {
    assert_eq!(action(Some("feat"), TreeKey::Down, &["feat"]), focus("fix"));
}

#[test]
fn expands_a_collapsed_folder_then_goes_to_its_first_child() {
    assert_eq!(
        action(Some("feat"), TreeKey::Right, &["feat"]),
        KeyAction::Toggle("feat".into())
    );
    assert_eq!(action(Some("feat"), TreeKey::Right, &[]), focus("feat/a"));
    assert_eq!(
        action(Some("main"), TreeKey::Right, &[]),
        KeyAction::Nothing
    );
}

#[test]
fn collapses_an_expanded_folder_else_goes_to_the_parent() {
    assert_eq!(
        action(Some("feat"), TreeKey::Left, &[]),
        KeyAction::Toggle("feat".into())
    );
    assert_eq!(action(Some("feat/b"), TreeKey::Left, &[]), focus("feat"));
    assert_eq!(action(Some("main"), TreeKey::Left, &[]), KeyAction::Nothing);
}

#[test]
fn space_clicks_and_enter_double_clicks() {
    assert_eq!(action(Some("main"), TreeKey::Space, &[]), KeyAction::Click);
    assert_eq!(
        action(Some("main"), TreeKey::Enter, &[]),
        KeyAction::DoubleClick
    );
}

#[test]
fn starts_from_the_first_row_without_focus() {
    assert_eq!(action(None, TreeKey::Down, &[]), focus("main"));
    assert_eq!(action(Some("gone"), TreeKey::End, &[]), focus("main"));
    assert_eq!(action(None, TreeKey::Enter, &[]), KeyAction::Nothing);
}
