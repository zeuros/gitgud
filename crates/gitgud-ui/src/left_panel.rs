//! The left panel: branches, remotes, tags, stashes, worktrees and agents, in collapsible sections under a filter.
//! A click selects the row's commit in the log; a double click (or Enter) checks out a branch or switches
//! to a worktree. The arrows move through the rows, and collapse or expand them.

mod background;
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
use gitgud_core::repos::{Action, Refresh, Repo};
use gitgud_git::worktree::Worktree;

use crate::agent_view::Agent;
use crate::app::ViewContext;
use crate::dialogs::Dialog;
use crate::dialogs::diverged_branch::DivergedBranch;
use crate::dialogs::new_agent::NewAgent;
use crate::fonts;
use crate::theme::Palette;
use background::Background;
use tree::{Item, KeyAction, Node, Row, Section, TreeKey};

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
    scroll_offset: f32,
    viewport_height: f32,
    scroll_to_focused_row: bool,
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
    let palette = crate::theme::palette(ui);
    let tree_id = ui.scope_id().with("left_panel_tree");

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

    let mut interaction: Option<(Interaction, String)> = None;
    ui.memory_mut(|memory| memory.interested_in_focus(tree_id, ui.layer_id()));
    let has_focus = ui.memory(|memory| memory.has_focus(tree_id));
    if has_focus {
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
        if let Some(key) = pressed_tree_key(ui) {
            interaction = on_key(state, key);
        }
    }

    let rows = tree::visible_rows(&state.tree, &state.collapsed_keys);
    let mut scroll_area = egui::ScrollArea::vertical()
        .id_salt("left_panel_rows")
        .auto_shrink(false);
    if state.scroll_to_focused_row {
        state.scroll_to_focused_row = false;
        if let Some(index) = rows
            .iter()
            .position(|row| Some(&row.node.key) == state.focused_key.as_ref())
        {
            let (top, bottom) = (index as f32 * ROW_HEIGHT, (index + 1) as f32 * ROW_HEIGHT);
            if top < state.scroll_offset {
                scroll_area = scroll_area.vertical_scroll_offset(top);
            } else if bottom > state.scroll_offset + state.viewport_height {
                scroll_area = scroll_area.vertical_scroll_offset(bottom - state.viewport_height);
            }
        }
    }

    let context = RowContext {
        palette,
        repo,
        background: &state.background,
        collapsed_keys: &state.collapsed_keys,
        focused_key: state.focused_key.as_deref(),
        has_focus,
        selected_sha: repo.selected_commit_sha(),
    };
    let output = ui
        .scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            scroll_area.show_rows(ui, ROW_HEIGHT, rows.len(), |ui, range| {
                let mut clicked = None;
                for row in &rows[range] {
                    let response = draw_row(ui, *row, &context);
                    if row.node.item == Item::Section(Section::Agents) {
                        new_agent_button(ui, &response, palette, view);
                    }
                    menus::row_menu(&response, row.node, view);
                    crate::drag_drop::left_panel_row(ui, &response, row.node, view);
                    let on_caret = row.node.is_expandable()
                        && response.interact_pointer_pos().is_some_and(|pointer| {
                            pointer.x < response.rect.left() + caret_right(row.depth)
                        });
                    let row_interaction = if response.clicked() && on_caret {
                        Some(Interaction::Toggle)
                    } else if response.double_clicked() {
                        Some(Interaction::DoubleClick)
                    } else if response.clicked() {
                        Some(Interaction::Click)
                    } else {
                        None
                    };
                    if let Some(row_interaction) = row_interaction {
                        clicked = Some((row_interaction, row.node.key.clone()));
                    }
                }
                clicked
            })
        })
        .inner;
    state.scroll_offset = output.state.clamped_offset().y;
    state.viewport_height = output.inner_rect.height();

    if let Some((_, key)) = &output.inner {
        state.focused_key = Some(key.clone());
        ui.memory_mut(|memory| memory.request_focus(tree_id));
    }
    let Some((interaction, key)) = output.inner.or(interaction) else {
        return;
    };
    let Some(node) = rows
        .iter()
        .find(|row| row.node.key == key)
        .map(|row| row.node.clone())
    else {
        return;
    };
    drop(rows);
    act(state, view, &node, interaction);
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

fn pressed_tree_key(ui: &Ui) -> Option<TreeKey> {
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
fn on_key(state: &mut LeftPanel, key: TreeKey) -> Option<(Interaction, String)> {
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

fn toggle(collapsed_keys: &mut HashSet<String>, key: String) {
    if !collapsed_keys.remove(&key) {
        collapsed_keys.insert(key);
    }
}

/// A click selects the row's commit, or toggles a row without one; a double click checks out a local branch or
/// switches to a worktree.
fn act(state: &mut LeftPanel, view: &mut ViewContext, node: &Node, interaction: Interaction) {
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
        view.open_agent(Agent::of_session(
            session,
            node.label.clone(),
            worktree_path,
            &ptys,
        ));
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
        Item::LocalBranch(branch) if !branch.is_head_pointed => {
            match repo.other_worktree_of(&branch.name) {
                Some(worktree_path) => view.act(Action::SwitchWorktree(worktree_path.into())),
                None => view.git(&["checkout", &branch.name], Refresh::All),
            }
        }
        Item::RemoteBranch(branch) => checkout_remote_branch(state, view, repo, &branch.name),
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

/// Checks out the local branch tracking a remote branch, creating it when there's none; one that diverged from
/// it asks first how to reconcile.
fn checkout_remote_branch(
    state: &LeftPanel,
    view: &mut ViewContext,
    repo: &Repo,
    remote_branch_name: &str,
) {
    let local_branch =
        repo.data().branches.iter().find(|branch| {
            branch.is_local() && branch.upstream.as_deref() == Some(remote_branch_name)
        });
    let Some(local_branch) = local_branch else {
        let (_, branch_name) = remote_branch_name
            .split_once('/')
            .unwrap_or(("", remote_branch_name));
        view.git(
            &["checkout", "-b", branch_name, "--track", remote_branch_name],
            Refresh::All,
        );
        return;
    };
    if let Some(worktree_path) = repo.other_worktree_of(&local_branch.name) {
        view.act(Action::SwitchWorktree(worktree_path.into()));
    } else if state
        .background
        .ahead_behind(&local_branch.name)
        .is_some_and(|counts| counts.is_diverged())
    {
        view.open_dialog(Dialog::DivergedBranch(DivergedBranch::new(
            &local_branch.name,
            remote_branch_name,
        )));
    } else if !local_branch.is_head_pointed {
        view.git(&["checkout", &local_branch.name], Refresh::All);
    }
}

fn switch_worktree(view: &mut ViewContext, repo: &Repo, path: &str) {
    if !repo.is_current_worktree(Path::new(path)) {
        view.act(Action::SwitchWorktree(path.into()));
    }
}

fn worktree_of<'a>(session: &LlmSession, repo: &'a Repo) -> Option<&'a Worktree> {
    let worktrees = &repo.data().worktrees;
    let paths: Vec<&str> = worktrees
        .iter()
        .map(|worktree| worktree.path.as_str())
        .collect();
    let path = worktree_holding(&session.cwd, &paths)?;
    worktrees.iter().find(|worktree| worktree.path == path)
}

/// The commit a row selects in the log.
fn commit_sha(item: &Item, repo: &Repo) -> Option<String> {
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

struct RowContext<'a> {
    palette: &'a Palette,
    repo: &'a Repo,
    background: &'a Background,
    collapsed_keys: &'a HashSet<String>,
    focused_key: Option<&'a str>,
    has_focus: bool,
    selected_sha: Option<&'a str>,
}

/// Text drawn right of a row's label.
struct Badge {
    text: String,
    color: Color32,
}

/// What a row shows.
struct RowLook {
    icon: &'static str,
    icon_color: Color32,
    label_color: Color32,
    label_family: FontFamily,
    badges: Vec<Badge>,
    tooltip: Option<String>,
}

/// The "+" at the right of the agents section's row: starts an agent.
fn new_agent_button(ui: &mut Ui, row: &egui::Response, palette: &Palette, view: &mut ViewContext) {
    let rect = egui::Rect::from_center_size(
        pos2(
            row.rect.right() - 4.0 - NEW_AGENT_BUTTON_WIDTH / 2.0,
            row.rect.center().y,
        ),
        vec2(NEW_AGENT_BUTTON_WIDTH, ROW_HEIGHT - 4.0),
    );
    let response = ui
        .interact(rect, row.id.with("new_agent"), Sense::click())
        .on_hover_text("New agent");
    if response.hovered() {
        ui.painter().rect_filled(rect, 4.0, palette.row_selected);
    }
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        PLUS,
        FontId::new(12.0, FontFamily::Proportional),
        palette.text_muted,
    );
    if response.clicked() {
        view.open_dialog(Dialog::NewAgent(NewAgent::new(
            view.settings.last_agent_cli.as_deref(),
        )));
    }
}

/// Where a row's caret ends, from the row's left.
fn caret_right(depth: usize) -> f32 {
    6.0 + depth as f32 * INDENT + CARET_WIDTH
}

fn draw_row(ui: &mut Ui, row: Row, context: &RowContext) -> egui::Response {
    let palette = context.palette;
    let node = row.node;
    let sense = if crate::drag_drop::is_left_panel_drag_source(&node.item) {
        Sense::click_and_drag()
    } else {
        Sense::click()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_HEIGHT), sense);
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let painter = ui.painter_at(rect);

    let is_focused = context.focused_key == Some(node.key.as_str());
    let shows_selected_commit = match commit_sha(&node.item, context.repo) {
        Some(sha) => context.selected_sha == Some(sha.as_str()),
        None => context.has_focus,
    };
    let fill = if is_focused && shows_selected_commit {
        palette.row_selected
    } else if response.hovered() {
        palette.row_hover
    } else {
        Color32::TRANSPARENT
    };
    painter.rect_filled(rect, 4.0, fill);
    if is_focused && context.has_focus {
        painter.rect_stroke(
            rect.shrink(1.0),
            4.0,
            Stroke::new(1.0, palette.primary),
            StrokeKind::Inside,
        );
    }

    let look = row_look(node, context);
    let font = FontId::new(crate::theme::BODY_SIZE, FontFamily::Proportional);
    let small_font = FontId::new(12.0, FontFamily::Proportional);
    let center_y = rect.center().y;
    let mut x = rect.left() + caret_right(row.depth) - CARET_WIDTH;

    if node.is_expandable() {
        let caret = if context.collapsed_keys.contains(&node.key) {
            CARET_RIGHT
        } else {
            CARET_DOWN
        };
        painter.text(
            pos2(x + 4.0, center_y),
            egui::Align2::CENTER_CENTER,
            caret,
            small_font.clone(),
            palette.text_muted,
        );
    }
    x += CARET_WIDTH;
    painter.text(
        pos2(x + ICON_WIDTH / 2.0, center_y),
        egui::Align2::CENTER_CENTER,
        look.icon,
        small_font.clone(),
        look.icon_color,
    );
    x += ICON_WIDTH + 4.0;

    let mut right = rect.right() - 8.0;
    if node.item == Item::Section(Section::Agents) {
        right -= NEW_AGENT_BUTTON_WIDTH;
    }
    for badge in look.badges.iter().rev() {
        let galley = painter.layout_no_wrap(badge.text.clone(), small_font.clone(), badge.color);
        right -= galley.size().x;
        painter.galley(
            pos2(right, center_y - galley.size().y / 2.0),
            galley,
            badge.color,
        );
        right -= 6.0;
    }

    let mut job = LayoutJob::simple_singleline(
        node.label.clone(),
        FontId::new(font.size, look.label_family),
        look.label_color,
    );
    job.wrap = TextWrapping::truncate_at_width((right - x).max(0.0));
    let galley = painter.layout_job(job);
    painter.galley(
        pos2(x, center_y - galley.size().y / 2.0),
        galley,
        look.label_color,
    );

    match look.tooltip {
        Some(tooltip) => response.on_hover_text(tooltip),
        None => response,
    }
}

fn row_look(node: &Node, context: &RowContext) -> RowLook {
    let palette = context.palette;
    let repo = context.repo;
    let look = |icon, badges| RowLook {
        icon,
        icon_color: palette.text_muted,
        label_color: palette.text,
        label_family: FontFamily::Proportional,
        badges,
        tooltip: None,
    };
    match &node.item {
        Item::Section(section) => {
            let icon = match section {
                Section::LocalBranches => LAPTOP,
                Section::Remotes => CLOUD,
                Section::Tags => fonts::TAG,
                Section::Stashes => fonts::STASH,
                Section::Worktrees => fonts::BRANCH,
                Section::Agents => TERMINAL,
            };
            let badges = if node.children.is_empty() {
                vec![muted(palette, section.empty_message())]
            } else {
                Vec::new()
            };
            RowLook {
                label_family: FontFamily::Name(fonts::BOLD.into()),
                label_color: palette.text_strong,
                ..look(icon, badges)
            }
        }
        Item::Folder => {
            let icon = if context.collapsed_keys.contains(&node.key) {
                fonts::FOLDER
            } else {
                fonts::FOLDER_OPEN
            };
            look(icon, Vec::new())
        }
        Item::Remote => look(CLOUD, Vec::new()),
        Item::LocalBranch(branch) => {
            let mut badges = ahead_behind_badges(palette, context.background, &branch.name);
            let other_worktree_path = repo.other_worktree_of(&branch.name);
            if other_worktree_path.is_some() {
                badges.push(muted(palette, TREE));
            }
            let tooltip = match other_worktree_path {
                Some(path) => format!("{}, checked out in {path}", branch.name),
                None => branch.name.clone(),
            };
            if branch.is_head_pointed {
                RowLook {
                    icon_color: palette.primary,
                    label_family: FontFamily::Name(fonts::SEMIBOLD.into()),
                    label_color: palette.text_strong,
                    tooltip: Some(tooltip),
                    ..look(CHECK, badges)
                }
            } else {
                RowLook {
                    tooltip: Some(tooltip),
                    ..look(fonts::BRANCH, badges)
                }
            }
        }
        Item::RemoteBranch(branch) => RowLook {
            tooltip: Some(branch.name.clone()),
            ..look(fonts::BRANCH, Vec::new())
        },
        Item::Tag(tag) => {
            let mut badges = Vec::new();
            if tag.local.is_some() {
                badges.push(muted(palette, LAPTOP));
            }
            if tag.remote.is_some() {
                badges.push(muted(palette, CLOUD));
            }
            let message = tag.local.as_ref().and_then(|tag| tag.message.as_deref());
            RowLook {
                tooltip: Some(match message {
                    Some(message) => format!("{}: {message}", tag.name),
                    None => tag.name.clone(),
                }),
                ..look(fonts::TAG, badges)
            }
        }
        Item::Stash(stash) => RowLook {
            label_color: palette.text_muted,
            tooltip: Some(format!("{}: {}", stash.stash_ref, stash.summary)),
            ..look(fonts::STASH, Vec::new())
        },
        Item::Worktree(worktree) | Item::AgentWorktree(worktree) => {
            let is_current = repo.is_current_worktree(Path::new(&worktree.path));
            let icon = if worktree.is_main {
                HOME
            } else if worktree.is_detached {
                SCISSORS
            } else {
                fonts::BRANCH
            };
            let mut badges = match (&node.item, &worktree.branch_name) {
                (Item::Worktree(_), Some(branch_name)) => {
                    ahead_behind_badges(palette, context.background, branch_name)
                }
                _ => Vec::new(),
            };
            if is_current {
                badges.push(Badge {
                    text: CHECK.to_string(),
                    color: palette.primary,
                });
            }
            RowLook {
                icon_color: if is_current {
                    palette.primary
                } else {
                    palette.text_muted
                },
                label_color: if is_current {
                    palette.text_strong
                } else {
                    palette.text_muted
                },
                tooltip: Some(match &worktree.branch_name {
                    Some(branch_name) => format!("{branch_name} · {}", worktree.path),
                    None => worktree.path.clone(),
                }),
                ..look(icon, badges)
            }
        }
        Item::Agent(session) => {
            let status = agent_status(session);
            let (status_word, status_color) = match status {
                AgentStatus::Working => ("working", palette.primary),
                AgentStatus::Waiting => ("needs you", palette.warning),
                AgentStatus::Running => ("running", palette.success),
                AgentStatus::Done => ("done", palette.text_muted),
                AgentStatus::Stopped => ("stopped", palette.danger),
            };
            let mut badges = Vec::new();
            if session.subagent.is_some() {
                badges.push(muted(palette, "subagent"));
            } else if session.tool != "claude" {
                badges.push(muted(palette, &session.tool));
            }
            badges.push(Badge {
                text: status_word.to_string(),
                color: status_color,
            });
            RowLook {
                icon_color: status_color,
                tooltip: Some(format!("{}: {}", session.tool, node.label)),
                ..look(CIRCLE, badges)
            }
        }
    }
}

fn muted(palette: &Palette, text: &str) -> Badge {
    Badge {
        text: text.to_string(),
        color: palette.text_muted,
    }
}

fn ahead_behind_badges(
    palette: &Palette,
    background: &Background,
    branch_name: &str,
) -> Vec<Badge> {
    let Some(counts) = background.ahead_behind(branch_name) else {
        return Vec::new();
    };
    [(ARROW_UP, counts.ahead), (ARROW_DOWN, counts.behind)]
        .into_iter()
        .filter(|(_, count)| *count > 0)
        .map(|(arrow, count)| muted(palette, &format!("{arrow}{count}")))
        .collect()
}
