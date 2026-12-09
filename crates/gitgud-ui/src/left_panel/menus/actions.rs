//! Drawing the menu entries and running the chosen command.

use super::*;

/// Drops the separators at the ends and those following another.
pub(super) fn tidy_separators(entries: Vec<Entry>) -> Vec<Entry> {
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

/// Draws `entries`; with `repo`, the merge items' labels warn of the conflicts they would make.
pub(super) fn draw_entries(
    ui: &mut egui::Ui,
    entries: &[Entry],
    repo: Option<&Repo>,
    chosen: &mut Option<Command>,
) {
    for entry in entries {
        match entry {
            Entry::Separator => crate::menu::separator(ui),
            Entry::Submenu(label, entries) => {
                crate::menu::submenu(ui, label, |ui| draw_entries(ui, entries, repo, chosen));
            }
            Entry::Item {
                label,
                command,
                is_enabled,
                tooltip,
                shortcut,
                merged_sha,
            } => {
                let warning = merged_sha.as_deref().zip(repo).and_then(|(sha, repo)| {
                    crate::menu::predicted_conflict_warning(ui, repo, label, sha)
                });
                let shown_label = warning
                    .as_ref()
                    .map_or(label.as_str(), |warning| &warning.label);
                let mut response =
                    crate::menu::shortcut_button(ui, *is_enabled, shown_label, *shortcut);
                if let Some(tooltip) = tooltip {
                    response = response.on_disabled_hover_text(tooltip);
                }
                if let Some(warning) = &warning {
                    response = response.on_hover_text(&warning.tooltip);
                }
                if response.clicked() {
                    *chosen = Some(command.clone());
                    ui.close();
                }
            }
        }
    }
}

pub(super) fn run(ctx: &egui::Context, command: Command, view: &mut ViewContext) {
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

pub(super) fn open_in_browser(url: &str) -> std::io::Result<()> {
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
pub(super) fn show_confirmation(ctx: &egui::Context, view: &mut ViewContext) {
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
    let modal = theme::modal(ctx, Id::unique("left-panel-confirmation-modal")).show(ctx, |ui| {
        let palette = theme::palette(ui);
        ui.set_max_width(400.0);
        ui.heading(&confirmation.title);
        if !confirmation.message.is_empty() {
            ui.label(&confirmation.message);
        }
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
