//! The left panel: branches, remotes, tags, stashes, worktrees and agents, in collapsible sections under a filter.
//! A click selects the row's commit in the log; a double click (or Enter) checks out a branch or switches
//! to a worktree. The arrows move through the rows, and collapse or expand them.

mod background;
pub use background::tracked_counts;
pub mod menus;
pub mod tree;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use egui::text::{LayoutJob, TextWrapping};
use egui::{
    Color32, EventFilter, FontFamily, FontId, Key, Margin, Modifiers, Sense, Stroke, StrokeKind,
    Ui, pos2, vec2,
};
use gitgud_core::agents::{AgentStatus, LlmSession, agent_name, agent_status, worktree_holding};
use gitgud_core::ahead_behind::AheadBehind;
use gitgud_core::repos::{Action, Refresh, Repo};
use gitgud_git::branch::{Branch, local_branch_of, parse_remote};
use gitgud_git::worktree::Worktree;

use crate::agent_view::Agent;
use crate::app::ViewContext;
use crate::dialogs::Dialog;
use crate::dialogs::diverged_branch::DivergedBranch;
use crate::dialogs::new_agent::NewAgent;
use crate::fonts;
use crate::theme::Palette;
use background::Background;
use sections::Sections;
use tree::{Item, KeyAction, Node, Row, Section, TreeKey};

mod interaction;
mod rows;
mod sections;

pub(crate) use interaction::checkout_branch;
use interaction::*;
use rows::*;

const ROW_HEIGHT: f32 = 26.0;
const INDENT: f32 = 14.0;
const ICON_WIDTH: f32 = 18.0;
const CARET_WIDTH: f32 = 12.0;

const LAPTOP: &str = "\u{f109}";
const CLOUD: &str = "\u{f0c2}";
const TERMINAL: &str = "\u{f120}";
const HOME: &str = "\u{f015}";
const SCISSORS: &str = "\u{f0c4}";
const CHECK: &str = "\u{f00c}";
const TREE: &str = "\u{f1bb}";
const ARROW_UP: &str = "\u{f062}";
const ARROW_DOWN: &str = "\u{f063}";
const CARET_RIGHT: &str = "\u{f0da}";
const CARET_DOWN: &str = "\u{f0d7}";
const CIRCLE: &str = "\u{f111}";
const PLUS: &str = "\u{f067}";
const NEW_AGENT_BUTTON_WIDTH: f32 = 22.0;

/// What the tree was built from: it's built again when one changes.
#[derive(Clone, Debug, PartialEq)]
struct TreeInputs {
    cwd: PathBuf,
    revision: u64,
    agents_revision: u64,
    filter: String,
}

/// The view's state kept between frames.
#[derive(Default)]
pub struct LeftPanel {
    filter: String,
    collapsed_keys: HashSet<String>,
    /// The keyboard's position: the row clicked last, or moved to.
    focused_key: Option<String>,
    background: Background,
    tree: Vec<Node>,
    tree_inputs: Option<TreeInputs>,
    sections: Sections,
    viewport_height: f32,
    scroll_to_focused_row: bool,
}

impl LeftPanel {
    /// Each section's share of the panel's height, in [`Section::ALL`]'s order.
    pub fn section_shares(&self) -> &[f32] {
        &self.sections.shares
    }

    /// Shares saved for another set of sections are dropped.
    pub fn restore_section_shares(&mut self, shares: Option<&[f32]>) {
        if let Some(shares) = shares
            && let Ok(shares) = shares.try_into()
        {
            self.sections.shares = shares;
        }
    }
}

/// What the user did to a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Interaction {
    /// A click on the row's caret.
    Toggle,
    Click,
    DoubleClick,
}

pub fn show(ui: &mut Ui, state: &mut LeftPanel, view: &mut ViewContext) {
    let Some(repo) = view.repos.current() else {
        return;
    };
    state.background.update(ui.ctx(), repo);
    rebuild_tree(state, repo);
    let tree_id = ui.scope_id().with("left_panel_tree");
    show_filter(ui, state, tree_id);
    let (has_focus, key_interaction) = keyboard_interaction(ui, state, tree_id);

    if std::mem::take(&mut state.scroll_to_focused_row)
        && let Some(focused_key) = &state.focused_key
    {
        state
            .sections
            .scroll_to(&state.tree, &state.collapsed_keys, focused_key);
    }
    let context = RowContext {
        palette: crate::theme::palette(ui),
        repo,
        background: &state.background,
        collapsed_keys: &state.collapsed_keys,
        focused_key: state.focused_key.as_deref(),
        has_focus,
        selected_sha: repo.selected_commit_sha(),
    };
    let clicked = sections::show(ui, &state.tree, &mut state.sections, &context, view);
    // A widget for the tree's id, else egui drops its focus the frame after.
    ui.interact(ui.min_rect(), tree_id, Sense::focusable_noninteractive());
    state.viewport_height = state
        .sections
        .viewport_height_of(&state.tree, state.focused_key.as_deref());

    if let Some((_, key)) = &clicked {
        state.focused_key = Some(key.clone());
        ui.memory_mut(|memory| memory.request_focus(tree_id));
    }
    if has_focus
        && let Some(focused_key) = &state.focused_key
        && let Some(node) = visible_node(state, focused_key)
    {
        menus::row_shortcuts(ui, &node, view);
    }
    let Some((interaction, key)) = clicked.or(key_interaction) else {
        return;
    };
    let Some(node) = visible_node(state, &key) else {
        return;
    };
    act(state, view, &node, interaction);
}

fn visible_node(state: &LeftPanel, key: &str) -> Option<Node> {
    tree::visible_rows(&state.tree, &state.collapsed_keys)
        .iter()
        .find(|row| row.node.key == key)
        .map(|row| row.node.clone())
}

/// The filter field; Down moves into the tree.
fn show_filter(ui: &mut Ui, state: &mut LeftPanel, tree_id: egui::Id) {
    let filter_response = egui::Frame::new()
        .inner_margin(Margin::symmetric(8, 6))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut state.filter)
                    .hint_text("Filter")
                    .desired_width(f32::INFINITY),
            )
        })
        .inner;
    if filter_response.has_focus()
        && ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowDown))
    {
        ui.memory_mut(|memory| memory.request_focus(tree_id));
    }
}

/// Whether the tree has the keyboard, and the interaction its key made with the focused row.
fn keyboard_interaction(
    ui: &Ui,
    state: &mut LeftPanel,
    tree_id: egui::Id,
) -> (bool, Option<(Interaction, String)>) {
    ui.memory_mut(|memory| memory.interested_in_focus(tree_id, ui.layer_id()));
    let has_focus = ui.memory(|memory| memory.has_focus(tree_id));
    if !has_focus {
        return (false, None);
    }
    ui.memory_mut(|memory| {
        memory.set_focus_lock_filter(
            tree_id,
            EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..Default::default()
            },
        )
    });
    (
        true,
        pressed_tree_key(ui).and_then(|key| on_key(state, key)),
    )
}

fn rebuild_tree(state: &mut LeftPanel, repo: &Repo) {
    let inputs = TreeInputs {
        cwd: repo.cwd().to_path_buf(),
        revision: repo.revision(),
        agents_revision: state.background.agents_revision(),
        filter: state.filter.clone(),
    };
    if state.tree_inputs.as_ref() == Some(&inputs) {
        return;
    }

    let data = repo.data();
    let background = &state.background;
    let remote_names: Vec<String> = data
        .remotes
        .iter()
        .map(|remote| remote.name.clone())
        .collect();
    let tree = tree::sections(HashMap::from([
        (
            Section::LocalBranches,
            tree::local_branch_tree(&data.branches),
        ),
        (
            Section::Remotes,
            tree::remote_tree(&data.branches, &remote_names),
        ),
        (Section::Tags, tree::tag_tree(repo.tags_by_name())),
        (Section::Stashes, tree::stash_rows(&data.stashes)),
        (
            Section::Worktrees,
            tree::worktree_rows(&data.worktrees, background.subagents()),
        ),
        (
            Section::Agents,
            tree::agent_tree(
                &data.worktrees,
                &repo.cwd().to_string_lossy(),
                background.sessions(),
                background.subagents(),
                |session| agent_name(session, background.title_of(session)).to_string(),
            ),
        ),
    ]));
    state.tree = tree::filtered(&tree, &state.filter);
    state.tree_inputs = Some(inputs);
}
