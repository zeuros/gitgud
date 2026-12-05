//! The left panel's context menus: branches, remotes, tags, stashes, worktrees and agents.
//! Each menu is built as data from the row's item, then drawn; destructive commands ask first in a modal.

use std::path::Path;

use egui::{Button, Id, Modal, RichText};
use gitgud_core::agents::LlmSession;
use gitgud_core::repos::{Action, Refresh, Repo};
use gitgud_git::branch::{Branch, local_branch_of, parse_remote};
use gitgud_git::permalink::remote_web_url;
use gitgud_git::stash::Stash;
use gitgud_git::tag::LocalAndRemoteTag;
use gitgud_git::worktree::{Worktree, worktree_name};

use crate::app::ViewContext;
use crate::dialogs::Dialog;
use crate::dialogs::add_remote::AddRemote;
use crate::dialogs::create_worktree::CreateWorktree;
use crate::dialogs::edit_remote::EditRemote;
use crate::dialogs::interactive_rebase::InteractiveRebase;
use crate::dialogs::new_agent::NewAgent;
use crate::dialogs::prompt::Prompt;
use crate::dialogs::set_upstream::SetUpstream;
use crate::left_panel::tree::{Item, Node, Section};
use crate::theme;
use crate::toasts::Toast;

const PENDING_CONFIRMATION_ID: &str = "left-panel-pending-confirmation";
const CONFIRMATION_DRAWN_PASS_ID: &str = "left-panel-confirmation-drawn-pass";

/// Opens the row's menu on a right click.
pub fn row_menu(response: &egui::Response, node: &Node, view: &mut ViewContext) {
    show_confirmation(&response.ctx, view);

    let Some(repo) = view.repos.current() else {
        return;
    };
    let entries = tidy_separators(entries(node, repo));
    if entries.is_empty() {
        return;
    }
    let mut chosen = None;
    response.context_menu(|ui| draw_entries(ui, &entries, &mut chosen));
    if let Some(command) = chosen {
        run(&response.ctx, command, view);
    }
}

/// What a menu item does.
#[derive(Clone, Debug, PartialEq)]
enum Command {
    Git(Vec<String>, Refresh),
    Act(Action),
    /// Commands run in order.
    Steps(Vec<Command>),
    Open(DialogRequest),
    Copy(String),
    OpenUrl(String),
    Confirm(Confirmation),
}

/// A dialog to open: [`Dialog`] itself isn't comparable nor cloneable.
#[derive(Clone, Debug, PartialEq)]
enum DialogRequest {
    /// `args` holds `{}` where the text goes.
    Prompt {
        title: String,
        initial_text: String,
        args: Vec<String>,
        refresh: Refresh,
    },
    AddRemote,
    EditRemote(String),
    SetUpstream(String),
    CreateWorktree(Option<String>),
    InteractiveRebase(String),
    NewAgent,
}

impl DialogRequest {
    fn dialog(self) -> Dialog {
        match self {
            DialogRequest::Prompt {
                title,
                initial_text,
                args,
                refresh,
            } => Dialog::Prompt(Prompt::new(&title, &initial_text, args, refresh)),
            DialogRequest::AddRemote => Dialog::AddRemote(AddRemote::default()),
            DialogRequest::EditRemote(name) => Dialog::EditRemote(EditRemote::new(&name)),
            DialogRequest::SetUpstream(name) => Dialog::SetUpstream(SetUpstream::new(&name)),
            DialogRequest::CreateWorktree(start_point) => {
                Dialog::CreateWorktree(CreateWorktree::new(start_point))
            }
            DialogRequest::InteractiveRebase(onto) => {
                Dialog::InteractiveRebase(InteractiveRebase::new(&onto))
            }
            DialogRequest::NewAgent => Dialog::NewAgent(NewAgent::default()),
        }
    }
}

/// A question before a destructive command: each choice runs its command; Cancel runs none.
#[derive(Clone, Debug, PartialEq)]
struct Confirmation {
    title: String,
    message: String,
    choices: Vec<(String, Command)>,
}

#[derive(Clone, Debug, PartialEq)]
enum Entry {
    Item {
        label: String,
        command: Command,
        is_enabled: bool,
        tooltip: Option<String>,
    },
    Submenu(String, Vec<Entry>),
    Separator,
}

fn item(label: impl Into<String>, command: Command) -> Entry {
    Entry::Item {
        label: label.into(),
        command,
        is_enabled: true,
        tooltip: None,
    }
}

fn disabled_item(label: impl Into<String>, tooltip: impl Into<String>) -> Entry {
    Entry::Item {
        label: label.into(),
        command: Command::Steps(Vec::new()),
        is_enabled: false,
        tooltip: Some(tooltip.into()),
    }
}

fn git(args: &[&str], refresh: Refresh) -> Command {
    Command::Git(args.iter().map(|arg| arg.to_string()).collect(), refresh)
}

fn prompt(title: String, initial_text: &str, args: &[&str], refresh: Refresh) -> Command {
    Command::Open(DialogRequest::Prompt {
        title,
        initial_text: initial_text.to_string(),
        args: args.iter().map(|arg| arg.to_string()).collect(),
        refresh,
    })
}

fn confirm(title: String, message: &str, choices: Vec<(&str, Command)>) -> Command {
    Command::Confirm(Confirmation {
        title,
        message: message.to_string(),
        choices: choices
            .into_iter()
            .map(|(label, command)| (label.to_string(), command))
            .collect(),
    })
}

/// The row's menu entries.
fn entries(node: &Node, repo: &Repo) -> Vec<Entry> {
    match &node.item {
        Item::Section(section) => section_entries(*section, repo),
        Item::Remote => remote_entries(&node.label, repo),
        Item::LocalBranch(branch) | Item::RemoteBranch(branch) => branch_entries(branch, repo),
        Item::Tag(tag) => tag_entries(tag, repo),
        Item::Stash(stash) => stash_entries(stash),
        Item::Worktree(worktree) | Item::AgentWorktree(worktree) => {
            worktree_entries(worktree, repo)
        }
        Item::Agent(session) => agent_entries(session, repo),
        Item::Folder => Vec::new(),
    }
}

fn section_entries(section: Section, repo: &Repo) -> Vec<Entry> {
    match section {
        Section::LocalBranches => vec![item(
            "Create branch at HEAD",
            prompt(
                "New branch name".into(),
                "",
                &["checkout", "-b", "{}"],
                Refresh::All,
            ),
        )],
        Section::Remotes => vec![
            item("Add remote", Command::Open(DialogRequest::AddRemote)),
            item(
                "Fetch all remotes",
                git(&["fetch", "--all", "--prune"], Refresh::LogsAndBranches),
            ),
        ],
        Section::Tags => match default_remote(repo) {
            Some(remote_name) => vec![item(
                format!("Push all tags to {remote_name}"),
                git(&["push", remote_name, "--tags"], Refresh::LogsAndBranches),
            )],
            None => Vec::new(),
        },
        Section::Stashes => vec![item(
            "Stash changes",
            git(&["stash", "push", "-u"], Refresh::All),
        )],
        Section::Worktrees => vec![
            item(
                "Create worktree",
                Command::Open(DialogRequest::CreateWorktree(None)),
            ),
            item(
                "Prune worktrees",
                git(&["worktree", "prune"], Refresh::LogsAndBranches),
            ),
        ],
        Section::Agents => vec![item(
            "New worktree agent",
            Command::Open(DialogRequest::NewAgent),
        )],
    }
}

/// Origin, else the first remote.
fn default_remote(repo: &Repo) -> Option<&str> {
    let remotes = &repo.data().remotes;
    remotes
        .iter()
        .find(|remote| remote.name == "origin")
        .or(remotes.first())
        .map(|remote| remote.name.as_str())
}

fn remote_entries(remote_name: &str, repo: &Repo) -> Vec<Entry> {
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
struct TrackingPair {
    remote_name: String,
    remote_branch_name: String,
    local_branch_name: String,
    has_local_branch: bool,
}

fn tracking_pair(branch: &Branch, repo: &Repo) -> TrackingPair {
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

fn branch_entries(branch: &Branch, repo: &Repo) -> Vec<Entry> {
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
fn checkout_entry(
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

fn reset_entry(head: &str, target: &str) -> Entry {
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

fn delete_branch_entry(branch: &Branch, pair: &TrackingPair, locked_by: Option<String>) -> Entry {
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

fn tag_entries(tag: &LocalAndRemoteTag, repo: &Repo) -> Vec<Entry> {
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

fn stash_entries(stash: &Stash) -> Vec<Entry> {
    let stash_ref = stash.stash_ref.as_str();
    vec![
        item(
            "Apply stash",
            git(&["stash", "apply", stash_ref], Refresh::All),
        ),
        item("Pop stash", git(&["stash", "pop", stash_ref], Refresh::All)),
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
        item("Copy stash SHA", Command::Copy(stash.sha.clone())),
    ]
}

fn worktree_entries(worktree: &Worktree, repo: &Repo) -> Vec<Entry> {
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

fn agent_entries(session: &LlmSession, repo: &Repo) -> Vec<Entry> {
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

/// Drops the separators at the ends and those following another.
fn tidy_separators(entries: Vec<Entry>) -> Vec<Entry> {
    let mut tidy: Vec<Entry> = Vec::new();
    for entry in entries {
        let entry = match entry {
            Entry::Submenu(label, entries) => Entry::Submenu(label, tidy_separators(entries)),
            other => other,
        };
        let follows_nothing = tidy.last().is_none_or(|last| *last == Entry::Separator);
        if entry == Entry::Separator && follows_nothing {
            continue;
        }
        tidy.push(entry);
    }
    if tidy.last() == Some(&Entry::Separator) {
        tidy.pop();
    }
    tidy
}

fn draw_entries(ui: &mut egui::Ui, entries: &[Entry], chosen: &mut Option<Command>) {
    for entry in entries {
        match entry {
            Entry::Separator => {
                ui.separator();
            }
            Entry::Submenu(label, entries) => {
                ui.menu_button(label, |ui| draw_entries(ui, entries, chosen));
            }
            Entry::Item {
                label,
                command,
                is_enabled,
                tooltip,
            } => {
                let mut response = ui.add_enabled(*is_enabled, Button::new(label));
                if let Some(tooltip) = tooltip {
                    response = response.on_disabled_hover_text(tooltip);
                }
                if response.clicked() {
                    *chosen = Some(command.clone());
                    ui.close();
                }
            }
        }
    }
}

fn run(ctx: &egui::Context, command: Command, view: &mut ViewContext) {
    match command {
        Command::Git(args, refresh) => {
            let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
            view.git(&arg_refs, refresh);
        }
        Command::Act(action) => view.act(action),
        Command::Steps(commands) => {
            for command in commands {
                run(ctx, command, view);
            }
        }
        Command::Open(request) => view.open_dialog(request.dialog()),
        Command::Copy(text) => {
            ctx.copy_text(text);
            view.toasts.push(Toast::success("Copied to the clipboard"));
        }
        Command::OpenUrl(url) => {
            if let Err(error) = open_in_browser(&url) {
                view.toasts.push(
                    Toast::error(format!("Couldn't open {url}")).with_detail(error.to_string()),
                );
            }
        }
        Command::Confirm(confirmation) => ctx.data_mut(|data| {
            data.insert_temp(Id::unique(PENDING_CONFIRMATION_ID), confirmation);
        }),
    }
}

fn open_in_browser(url: &str) -> std::io::Result<()> {
    let mut command = if cfg!(target_os = "windows") {
        let mut command = std::process::Command::new("cmd");
        command.args(["/C", "start", ""]);
        command
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else {
        std::process::Command::new("xdg-open")
    };
    command.arg(url).spawn().map(|_| ())
}

/// Draws the pending confirmation, once per pass: `row_menu` runs for every visible row.
fn show_confirmation(ctx: &egui::Context, view: &mut ViewContext) {
    let pending_id = Id::unique(PENDING_CONFIRMATION_ID);
    let Some(confirmation) = ctx.data(|data| data.get_temp::<Confirmation>(pending_id)) else {
        return;
    };
    let pass = ctx.cumulative_pass_nr();
    let drawn_pass_id = Id::unique(CONFIRMATION_DRAWN_PASS_ID);
    if ctx.data(|data| data.get_temp::<u64>(drawn_pass_id)) == Some(pass) {
        return;
    }
    ctx.data_mut(|data| data.insert_temp(drawn_pass_id, pass));

    let mut chosen: Option<Command> = None;
    let mut is_cancelled = false;
    let modal = Modal::new(Id::unique("left-panel-confirmation-modal")).show(ctx, |ui| {
        let palette = theme::palette(ui);
        ui.set_max_width(400.0);
        ui.heading(&confirmation.title);
        ui.label(&confirmation.message);
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            for (index, (label, command)) in confirmation.choices.iter().enumerate() {
                // The last choice is the most destructive.
                let text = if index + 1 == confirmation.choices.len() {
                    RichText::new(label).color(palette.danger)
                } else {
                    RichText::new(label)
                };
                if ui.add(Button::new(text)).clicked() {
                    chosen = Some(command.clone());
                }
            }
            is_cancelled = ui.button("Cancel").clicked();
        });
    });
    if chosen.is_none() && !is_cancelled && !modal.should_close() {
        return;
    }

    ctx.data_mut(|data| data.remove::<Confirmation>(pending_id));
    if let Some(command) = chosen {
        run(ctx, command, view);
    }
}

#[cfg(test)]
mod tests {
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
}
