//! How a row looks and is drawn: icon, caret, label, badges.

use super::*;

pub(super) struct RowContext<'a> {
    pub(super) palette: &'a Palette,
    pub(super) repo: &'a Repo,
    pub(super) background: &'a Background,
    pub(super) collapsed_keys: &'a HashSet<String>,
    pub(super) focused_key: Option<&'a str>,
    pub(super) has_focus: bool,
    pub(super) selected_sha: Option<&'a str>,
}

/// Text drawn right of a row's label.
pub(super) struct Badge {
    text: String,
    color: Color32,
}

/// What a row shows.
pub(super) struct RowLook {
    icon: &'static str,
    icon_color: Color32,
    label_color: Color32,
    label_family: FontFamily,
    badges: Vec<Badge>,
    tooltip: Option<String>,
}

/// The "+" at the right of the agents section's row: starts an agent.
pub(super) fn new_agent_button(
    ui: &mut Ui,
    row: &egui::Response,
    palette: &Palette,
    view: &mut ViewContext,
) {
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
pub(super) fn caret_right(depth: usize) -> f32 {
    6.0 + depth as f32 * INDENT + CARET_WIDTH
}

pub(super) fn draw_row(ui: &mut Ui, row: Row, context: &RowContext) -> egui::Response {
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

pub(super) fn row_look(node: &Node, context: &RowContext) -> RowLook {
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

pub(super) fn muted(palette: &Palette, text: &str) -> Badge {
    Badge {
        text: text.to_string(),
        color: palette.text_muted,
    }
}

pub(super) fn ahead_behind_badges(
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

/// Draws the visible rows with their menus and drag and drop; returns the row clicked and how.
pub(super) fn show_rows(
    ui: &mut Ui,
    scroll_area: egui::ScrollArea,
    rows: &[Row],
    context: &RowContext,
    view: &mut ViewContext,
) -> egui::scroll_area::ScrollAreaOutput<Option<(Interaction, String)>> {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        scroll_area.show_rows(ui, ROW_HEIGHT, rows.len(), |ui, range| {
            let mut clicked = None;
            for row in &rows[range] {
                let response = draw_row(ui, *row, context);
                if row.node.item == Item::Section(Section::Agents) {
                    new_agent_button(ui, &response, context.palette, view);
                }
                menus::row_menu(&response, row.node, view);
                crate::drag_drop::left_panel_row(ui, &response, row.node, view);
                if let Some(interaction) = row_interaction(&response, *row) {
                    clicked = Some((interaction, row.node.key.clone()));
                }
            }
            clicked
        })
    })
    .inner
}

fn row_interaction(response: &egui::Response, row: Row) -> Option<Interaction> {
    let on_caret = row.node.is_expandable()
        && response
            .interact_pointer_pos()
            .is_some_and(|pointer| pointer.x < response.rect.left() + caret_right(row.depth));
    if response.clicked() && on_caret {
        Some(Interaction::Toggle)
    } else if response.double_clicked() {
        Some(Interaction::DoubleClick)
    } else if response.clicked() {
        Some(Interaction::Click)
    } else {
        None
    }
}
