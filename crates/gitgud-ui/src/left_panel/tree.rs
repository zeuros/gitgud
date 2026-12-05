//! The left panel's rows as one tree: its sections, their folders and items; the rows shown and the keys moving
//! between them.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use gitgud_core::agents::{LlmSession, sessions_by_worktree};
use gitgud_git::branch::Branch;
use gitgud_git::stash::Stash;
use gitgud_git::tag::LocalAndRemoteTag;
use gitgud_git::worktree::Worktree;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    LocalBranches,
    Remotes,
    Tags,
    Stashes,
    Worktrees,
    Agents,
}

impl Section {
    pub const ALL: [Section; 6] = [
        Section::LocalBranches,
        Section::Remotes,
        Section::Tags,
        Section::Stashes,
        Section::Worktrees,
        Section::Agents,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Section::LocalBranches => "Local",
            Section::Remotes => "Remote",
            Section::Tags => "Tags",
            Section::Stashes => "Stashes",
            Section::Worktrees => "Worktrees",
            Section::Agents => "Agents",
        }
    }

    pub fn empty_message(self) -> &'static str {
        match self {
            Section::LocalBranches => "No local branches",
            Section::Remotes => "No remotes",
            Section::Tags => "No tags",
            Section::Stashes => "No stashes",
            Section::Worktrees => "No worktrees",
            Section::Agents => "No agent running",
        }
    }

    fn key(self) -> String {
        format!("section:{}", self.title())
    }
}

/// What a row shows.
#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Section(Section),
    /// A part of a branch or tag name shared by several of them.
    Folder,
    /// A remote's folder, listed even without fetched branches.
    Remote,
    LocalBranch(Branch),
    RemoteBranch(Branch),
    Tag(LocalAndRemoteTag),
    Stash(Stash),
    Worktree(Worktree),
    /// A worktree holding agents, in the agents section.
    AgentWorktree(Worktree),
    Agent(LlmSession),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// Unique in the panel.
    pub key: String,
    pub label: String,
    pub item: Item,
    pub children: Vec<Node>,
}

impl Node {
    fn new(key: String, label: impl Into<String>, item: Item) -> Self {
        Self {
            key,
            label: label.into(),
            item,
            children: Vec::new(),
        }
    }

    pub fn is_expandable(&self) -> bool {
        !self.children.is_empty()
    }
}

/// Nests items in folders by the `/`-separated parts of their name; keys are `key_prefix` and the path.
pub fn path_tree<T>(
    items: impl IntoIterator<Item = T>,
    key_prefix: &str,
    name_of: impl Fn(&T) -> String,
    item_of: impl Fn(T) -> Item,
) -> Vec<Node> {
    let mut roots = Vec::new();
    for value in items {
        let name = name_of(&value);
        let parts: Vec<&str> = name.split('/').collect();
        insert(
            &mut roots,
            &format!("{key_prefix}{}", parts[0]),
            &parts,
            item_of(value),
        );
    }
    roots
}

fn insert(nodes: &mut Vec<Node>, key: &str, parts: &[&str], leaf: Item) {
    let [label, rest @ ..] = parts else { return };
    if rest.is_empty() {
        nodes.push(Node::new(key.to_string(), *label, leaf));
        return;
    }
    let index = match nodes
        .iter()
        .position(|node| node.key == key && node.item == Item::Folder)
    {
        Some(index) => index,
        None => {
            nodes.push(Node::new(key.to_string(), *label, Item::Folder));
            nodes.len() - 1
        }
    };
    let child_key = format!("{key}/{}", rest[0]);
    insert(&mut nodes[index].children, &child_key, rest, leaf);
}

pub fn local_branch_tree(branches: &[Branch]) -> Vec<Node> {
    path_tree(
        branches.iter().filter(|branch| branch.is_local()),
        "local:",
        |branch| branch.name.clone(),
        |branch| Item::LocalBranch(branch.clone()),
    )
}

/// One folder per remote, an empty one for a remote without fetched branches.
pub fn remote_tree(branches: &[Branch], remote_names: &[String]) -> Vec<Node> {
    let mut folders = path_tree(
        branches.iter().filter(|branch| branch.is_remote()),
        "remote:",
        |branch| branch.name.clone(),
        |branch| Item::RemoteBranch(branch.clone()),
    );
    for folder in &mut folders {
        folder.item = Item::Remote;
    }
    for remote_name in remote_names {
        if !folders.iter().any(|folder| folder.label == *remote_name) {
            folders.push(Node::new(
                format!("remote:{remote_name}"),
                remote_name,
                Item::Remote,
            ));
        }
    }
    folders
}

/// The newest version first: names compared with their numbers as numbers, in reverse.
pub fn tag_tree(tags: &[LocalAndRemoteTag]) -> Vec<Node> {
    let mut sorted: Vec<&LocalAndRemoteTag> = tags.iter().collect();
    sorted.sort_by(|a, b| natural_cmp(&b.name, &a.name));
    path_tree(
        sorted,
        "tag:",
        |tag| tag.name.clone(),
        |tag| Item::Tag(tag.clone()),
    )
}

/// Compares runs of digits by their value, the rest by character: `v2` < `v10`.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (mut a, mut b) = (a, b);
    loop {
        match (a.chars().next(), b.chars().next()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(char_a), Some(char_b)) if char_a.is_ascii_digit() && char_b.is_ascii_digit() => {
                let digits_a = a.len() - a.trim_start_matches(|c: char| c.is_ascii_digit()).len();
                let digits_b = b.len() - b.trim_start_matches(|c: char| c.is_ascii_digit()).len();
                let (number_a, number_b) = (
                    a[..digits_a].trim_start_matches('0'),
                    b[..digits_b].trim_start_matches('0'),
                );
                let order = number_a
                    .len()
                    .cmp(&number_b.len())
                    .then_with(|| number_a.cmp(number_b));
                if order != Ordering::Equal {
                    return order;
                }
                (a, b) = (&a[digits_a..], &b[digits_b..]);
            }
            (Some(char_a), Some(char_b)) => {
                let order = char_a
                    .to_lowercase()
                    .cmp(char_b.to_lowercase())
                    .then(char_a.cmp(&char_b));
                if order != Ordering::Equal {
                    return order;
                }
                (a, b) = (&a[char_a.len_utf8()..], &b[char_b.len_utf8()..]);
            }
        }
    }
}

pub fn stash_rows(stashes: &[Stash]) -> Vec<Node> {
    stashes
        .iter()
        .map(|stash| {
            Node::new(
                format!("stash:{}", stash.sha),
                &stash.summary,
                Item::Stash(stash.clone()),
            )
        })
        .collect()
}

/// The worktree's name in the lists: the task of the subagent it was made for, else its branch.
pub fn worktree_label(worktree: &Worktree, subagents: &[LlmSession]) -> String {
    subagents
        .iter()
        .find(|session| {
            session
                .subagent
                .as_ref()
                .is_some_and(|subagent| subagent.worktree_path.as_deref() == Some(&worktree.path))
        })
        .and_then(|session| session.name.clone())
        .or_else(|| worktree.branch_name.clone())
        .unwrap_or_else(|| "HEAD".to_string())
}

pub fn worktree_rows(worktrees: &[Worktree], subagents: &[LlmSession]) -> Vec<Node> {
    worktrees
        .iter()
        .map(|worktree| {
            Node::new(
                format!("worktree:{}", worktree.path),
                worktree_label(worktree, subagents),
                Item::Worktree(worktree.clone()),
            )
        })
        .collect()
}

fn agent_key(session: &LlmSession) -> String {
    match (&session.session_id, session.pid) {
        (Some(session_id), _) => format!("agent:{session_id}"),
        (None, Some(pid)) => format!("agent:pid:{pid}"),
        (None, None) => format!("agent:{}:{}", session.tool, session.cwd),
    }
}

/// The running agents, then their subagents, under the worktree each runs in: the current worktree first.
/// `name_of` gives an agent's label.
pub fn agent_tree(
    worktrees: &[Worktree],
    current_worktree_path: &str,
    sessions: &[LlmSession],
    subagents: &[LlmSession],
    name_of: impl Fn(&LlmSession) -> String,
) -> Vec<Node> {
    let worktree_paths: Vec<&str> = worktrees
        .iter()
        .map(|worktree| worktree.path.as_str())
        .collect();
    let sessions_in = sessions_by_worktree(sessions, &worktree_paths);
    let subagents_in = sessions_by_worktree(subagents, &worktree_paths);
    let empty = Vec::new();
    let mut groups: Vec<Node> = worktrees
        .iter()
        .filter_map(|worktree| {
            let path = worktree.path.as_str();
            let agents: Vec<Node> = sessions_in
                .get(path)
                .unwrap_or(&empty)
                .iter()
                .chain(subagents_in.get(path).unwrap_or(&empty))
                .map(|session| {
                    Node::new(
                        agent_key(session),
                        name_of(session),
                        Item::Agent((*session).clone()),
                    )
                })
                .collect();
            (!agents.is_empty()).then(|| Node {
                children: agents,
                ..Node::new(
                    format!("agents:{path}"),
                    worktree_label(worktree, subagents),
                    Item::AgentWorktree(worktree.clone()),
                )
            })
        })
        .collect();
    groups.sort_by_key(|group| group.key != format!("agents:{current_worktree_path}"));
    groups
}

/// The panel's sections holding their rows.
pub fn sections(mut rows_by_section: HashMap<Section, Vec<Node>>) -> Vec<Node> {
    Section::ALL
        .into_iter()
        .map(|section| Node {
            children: rows_by_section.remove(&section).unwrap_or_default(),
            ..Node::new(section.key(), section.title(), Item::Section(section))
        })
        .collect()
}

/// The rows whose label or key holds `query` (case ignored), with the folders and sections leading to them;
/// sections are always kept.
pub fn filtered(nodes: &[Node], query: &str) -> Vec<Node> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return nodes.to_vec();
    }
    nodes
        .iter()
        .filter_map(|node| filtered_node(node, &query))
        .collect()
}

fn filtered_node(node: &Node, query: &str) -> Option<Node> {
    if matches!(node.item, Item::Section(_)) || node.is_expandable() {
        let children: Vec<Node> = node
            .children
            .iter()
            .filter_map(|child| filtered_node(child, query))
            .collect();
        let keep = matches!(node.item, Item::Section(_)) || !children.is_empty();
        return keep.then(|| Node {
            children,
            ..node.clone()
        });
    }
    let matches =
        node.label.to_lowercase().contains(query) || node.key.to_lowercase().contains(query);
    matches.then(|| node.clone())
}

/// A row as shown: its node and its depth in the tree.
#[derive(Clone, Copy, Debug)]
pub struct Row<'a> {
    pub node: &'a Node,
    pub depth: usize,
}

/// The nodes in display order, skipping the children of collapsed nodes.
pub fn visible_rows<'a>(nodes: &'a [Node], collapsed_keys: &HashSet<String>) -> Vec<Row<'a>> {
    let mut rows = Vec::new();
    push_rows(&mut rows, nodes, collapsed_keys, 0);
    rows
}

fn push_rows<'a>(
    rows: &mut Vec<Row<'a>>,
    nodes: &'a [Node],
    collapsed_keys: &HashSet<String>,
    depth: usize,
) {
    for node in nodes {
        rows.push(Row { node, depth });
        if !collapsed_keys.contains(&node.key) {
            push_rows(rows, &node.children, collapsed_keys, depth + 1);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeKey {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    Left,
    Right,
    /// Selects the row's commit, as a click does.
    Space,
    /// Acts as a double click.
    Enter,
}

/// What a key does in the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KeyAction {
    Focus(String),
    Toggle(String),
    Click,
    DoubleClick,
    Nothing,
}

/// The action of `key` with the focus on `focused_key`. Up / Down / Page Up / Page Down / Home / End move the
/// focus; Right expands a node, then goes to its first child; Left collapses it, else goes to its parent.
/// Without focus, any move starts from the first row.
pub fn key_action(
    rows: &[Row],
    focused_key: Option<&str>,
    key: TreeKey,
    page_rows: usize,
    collapsed_keys: &HashSet<String>,
) -> KeyAction {
    let focus_at = |index: isize| {
        let clamped = index.clamp(0, rows.len() as isize - 1);
        rows.get(clamped as usize)
            .map_or(KeyAction::Nothing, |row| {
                KeyAction::Focus(row.node.key.clone())
            })
    };
    let Some(index) = rows
        .iter()
        .position(|row| Some(row.node.key.as_str()) == focused_key)
    else {
        return match key {
            TreeKey::Space | TreeKey::Enter => KeyAction::Nothing,
            _ => focus_at(0),
        };
    };

    let Row { node, depth } = rows[index];
    let index = index as isize;
    let page = page_rows.max(1) as isize;
    let is_expanded = node.is_expandable() && !collapsed_keys.contains(&node.key);
    match key {
        TreeKey::Up => focus_at(index - 1),
        TreeKey::Down => focus_at(index + 1),
        TreeKey::PageUp => focus_at(index - page),
        TreeKey::PageDown => focus_at(index + page),
        TreeKey::Home => focus_at(0),
        TreeKey::End => focus_at(rows.len() as isize - 1),
        TreeKey::Right if !node.is_expandable() => KeyAction::Nothing,
        TreeKey::Right if is_expanded => focus_at(index + 1),
        TreeKey::Right => KeyAction::Toggle(node.key.clone()),
        TreeKey::Left if is_expanded => KeyAction::Toggle(node.key.clone()),
        TreeKey::Left => rows[..index as usize]
            .iter()
            .rev()
            .find(|row| row.depth + 1 == depth)
            .map_or(KeyAction::Nothing, |parent| {
                KeyAction::Focus(parent.node.key.clone())
            }),
        TreeKey::Space => KeyAction::Click,
        TreeKey::Enter => KeyAction::DoubleClick,
    }
}

#[cfg(test)]
mod tests {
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
}
