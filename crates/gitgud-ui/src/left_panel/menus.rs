//! The left panel's context menus: branches, remotes, tags, stashes, worktrees and agents.
//! Each menu is built as data from the row's item, then drawn; destructive commands ask first in a modal.

use std::collections::HashMap;
use std::path::Path;

use egui::{Button, Id, Key, KeyboardShortcut, RichText};
use gitgud_core::agents::LlmSession;
use gitgud_core::ahead_behind::AheadBehind;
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

mod actions;
mod branch;
mod other_refs;

use actions::*;
use branch::*;
use other_refs::*;

const PENDING_CONFIRMATION_ID: &str = "left-panel-pending-confirmation";
const CONFIRMATION_DRAWN_PASS_ID: &str = "left-panel-confirmation-drawn-pass";

/// Opens the row's menu on a right click.
pub fn row_menu(response: &egui::Response, node: &Node, view: &mut ViewContext) {
    show_confirmation(&response.ctx, view);

    let Some(repo) = view.repos.current() else {
        return;
    };
    let counts_by_branch_name = super::tracked_counts(&response.ctx);
    let entries = entries(node, repo, &counts_by_branch_name);
    show_menu(response, entries, view);
}

/// Opens a stash's menu on a right click, as its row in the left panel does.
pub fn stash_menu(response: &egui::Response, stash: &Stash, view: &mut ViewContext) {
    show_confirmation(&response.ctx, view);
    show_menu(response, stash_entries(stash), view);
}

/// Opens a branch's menu on a right click, as its row in the left panel does.
pub fn branch_menu(response: &egui::Response, branch: &Branch, view: &mut ViewContext) {
    show_confirmation(&response.ctx, view);
    let Some(repo) = view.repos.current() else {
        return;
    };
    let counts_by_branch_name = super::tracked_counts(&response.ctx);
    let entries = branch_entries(branch, repo, &counts_by_branch_name);
    show_menu(response, entries, view);
}

/// Opens a tag's menu on a right click, as its row in the left panel does.
pub fn tag_menu(response: &egui::Response, tag: &LocalAndRemoteTag, view: &mut ViewContext) {
    show_confirmation(&response.ctx, view);
    let Some(repo) = view.repos.current() else {
        return;
    };
    show_menu(response, tag_entries(tag, repo), view);
}

/// Runs the item of the row's menu whose shortcut was pressed.
pub fn row_shortcuts(ui: &mut egui::Ui, node: &Node, view: &mut ViewContext) {
    let Some(repo) = view.repos.current() else {
        return;
    };
    let counts_by_branch_name = super::tracked_counts(ui.ctx());
    let mut chosen = None;
    crate::menu::run_shortcuts(ui, |ui| {
        let entries = entries(node, repo, &counts_by_branch_name);
        draw_entries(ui, &entries, None, &mut chosen);
    });
    if let Some(command) = chosen {
        run(ui.ctx(), command, view);
    }
}

/// Runs the item of the stash's menu whose shortcut was pressed.
pub fn stash_shortcuts(ui: &mut egui::Ui, stash: &Stash, view: &mut ViewContext) {
    let mut chosen = None;
    crate::menu::run_shortcuts(ui, |ui| {
        draw_entries(ui, &stash_entries(stash), None, &mut chosen);
    });
    if let Some(command) = chosen {
        run(ui.ctx(), command, view);
    }
}

fn show_menu(response: &egui::Response, entries: Vec<Entry>, view: &mut ViewContext) {
    let entries = tidy_separators(entries);
    if entries.is_empty() {
        return;
    }
    let mut chosen = None;
    let repo = view.repos.current();
    response.context_menu(|ui| draw_entries(ui, &entries, repo, &mut chosen));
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
        shortcut: Option<KeyboardShortcut>,
        /// The commit the item merges into HEAD (or rebases it onto): its label warns of their conflicts.
        merged_sha: Option<String>,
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
        shortcut: None,
        merged_sha: None,
    }
}

/// An item merging `merged_sha` into HEAD, or rebasing HEAD onto it.
fn merge_item(label: String, command: Command, merged_sha: &str) -> Entry {
    Entry::Item {
        label,
        command,
        is_enabled: true,
        tooltip: None,
        shortcut: None,
        merged_sha: Some(merged_sha.to_string()),
    }
}

/// An item also run by `shortcut`.
fn shortcut_item(label: impl Into<String>, command: Command, shortcut: KeyboardShortcut) -> Entry {
    Entry::Item {
        label: label.into(),
        command,
        is_enabled: true,
        tooltip: None,
        shortcut: Some(shortcut),
        merged_sha: None,
    }
}

fn disabled_item(label: impl Into<String>, tooltip: impl Into<String>) -> Entry {
    Entry::Item {
        label: label.into(),
        command: Command::Steps(Vec::new()),
        is_enabled: false,
        tooltip: Some(tooltip.into()),
        shortcut: None,
        merged_sha: None,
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
fn entries(
    node: &Node,
    repo: &Repo,
    counts_by_branch_name: &HashMap<String, AheadBehind>,
) -> Vec<Entry> {
    match &node.item {
        Item::Section(section) => section_entries(*section, repo),
        Item::Remote => remote_entries(&node.label, repo),
        Item::LocalBranch(branch) | Item::RemoteBranch(branch) => {
            branch_entries(branch, repo, counts_by_branch_name)
        }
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

#[cfg(test)]
mod tests;
