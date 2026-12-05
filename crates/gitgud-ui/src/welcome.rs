//! The welcome screen and the new-tab page: open or reopen a repository.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use egui::{Align2, Button, FontFamily, FontId, Id, Rect, RichText, Sense, Ui, pos2, vec2};
use gitgud_core::repos::{Action, FoundRepository, find_repository};

use crate::app::ViewContext;
use crate::dialogs::Dialog;
use crate::dialogs::clone_repo::CloneRepo;
use crate::toasts::Toast;
use crate::{fonts, theme};

const CONTENT_WIDTH: f32 = 480.0;
const RECENT_ROW_HEIGHT: f32 = 48.0;
const REMOVE_SIZE: f32 = 24.0;

/// The view's state kept between frames.
#[derive(Default)]
pub struct Welcome {
    /// The repository of the folder picked or clicked, looked up on a worker thread;
    /// `None` when the folder picker was cancelled.
    opening: Option<Receiver<Option<FolderLookup>>>,
    /// The frame this page was last drawn in, to tell when it shows again.
    last_shown_pass: Option<u64>,
}

struct FolderLookup {
    folder: PathBuf,
    found: Option<FoundRepository>,
}

pub fn show(ui: &mut Ui, state: &mut Welcome, view: &mut ViewContext) {
    let pass = ui.ctx().cumulative_pass_nr();
    let appeared = state.last_shown_pass.is_none_or(|last| last + 1 < pass);
    state.last_shown_pass = Some(pass);
    if appeared {
        for id in missing_folders(view.repos.recent_repo_ids()) {
            view.act(Action::RemoveRecent(id));
        }
    }
    receive(state, view);

    let palette = theme::palette(ui);
    let width = CONTENT_WIDTH.min(ui.available_width() - 32.0);
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.18).min(160.0));
        ui.label(
            RichText::new("GitGud")
                .font(FontId::new(36.0, FontFamily::Name(fonts::BOLD.into())))
                .color(palette.primary),
        );
        ui.add_space(24.0);

        let is_opening = state.opening.is_some();
        let open = Button::new(
            RichText::new(format!("{}  Open", fonts::FOLDER_OPEN)).color(palette.primary_text),
        )
        .fill(palette.primary)
        .min_size(vec2(140.0, 36.0));
        if ui
            .add_enabled(!is_opening, open)
            .on_hover_text("Open a repository's folder")
            .clicked()
        {
            pick_folder(ui.ctx(), state);
        }
        ui.add_space(8.0);
        if ui
            .add(Button::new("Clone").min_size(vec2(140.0, 36.0)))
            .on_hover_text("Clone a repository from a URL")
            .clicked()
        {
            view.open_dialog(Dialog::CloneRepo(CloneRepo::default()));
        }
        ui.add_space(32.0);

        if !view.repos.recent_repo_ids().is_empty() {
            ui.allocate_ui(vec2(width, 0.0), |ui| {
                recent_list(ui, state, view, width);
            });
        }
    });
}

/// The recent repositories under their header: a click opens one, the cross forgets it.
fn recent_list(ui: &mut Ui, state: &mut Welcome, view: &mut ViewContext, width: f32) {
    let palette = theme::palette(ui);
    let repos = view.repos;
    let recent_ids = repos.recent_repo_ids();
    ui.vertical(|ui| {
        ui.label(
            RichText::new("RECENT REPOSITORIES")
                .small()
                .color(palette.text_muted),
        );
        ui.add_space(4.0);
        for id in recent_ids {
            let (rect, response) =
                ui.allocate_exact_size(vec2(width, RECENT_ROW_HEIGHT), Sense::click());
            let remove_rect = Rect::from_center_size(
                pos2(rect.right() - 8.0 - REMOVE_SIZE / 2.0, rect.center().y),
                vec2(REMOVE_SIZE, REMOVE_SIZE),
            );
            let remove = ui
                .interact(
                    remove_rect,
                    Id::NULL.with(("remove_recent", id)),
                    Sense::click(),
                )
                .on_hover_text("Remove from the list");
            let painter = ui.painter();
            if response.hovered() || remove.hovered() {
                painter.rect_filled(rect, 6, palette.row_hover);
            }

            let text_left = rect.left() + 12.0;
            painter.text(
                pos2(text_left, rect.top() + 7.0),
                Align2::LEFT_TOP,
                folder_name(id),
                FontId::new(theme::BODY_SIZE, FontFamily::Name(fonts::SEMIBOLD.into())),
                palette.text_strong,
            );
            painter.text(
                pos2(text_left, rect.bottom() - 7.0),
                Align2::LEFT_BOTTOM,
                id.display().to_string(),
                FontId::proportional(12.0),
                palette.text_muted,
            );
            if response.hovered() || remove.hovered() {
                if remove.hovered() {
                    painter.circle_filled(
                        remove_rect.center(),
                        REMOVE_SIZE / 2.0,
                        palette.row_hover,
                    );
                }
                painter.text(
                    remove_rect.center(),
                    Align2::CENTER_CENTER,
                    fonts::CLOSE,
                    FontId::proportional(11.0),
                    palette.text_muted,
                );
            }

            if remove.clicked() {
                view.act(Action::RemoveRecent(id.clone()));
            } else if response.clicked() && state.opening.is_none() {
                look_up_folder(ui.ctx(), state, id.clone());
            }
        }
    });
}

/// Asks for a folder with the system's picker, on a worker thread, then looks its repository up.
fn pick_folder(ctx: &egui::Context, state: &mut Welcome) {
    let (sender, receiver) = channel();
    state.opening = Some(receiver);
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let lookup = rfd::FileDialog::new()
            .set_title("Open a repository")
            .pick_folder()
            .map(lookup_folder);
        let _ = sender.send(lookup);
        ctx.request_repaint();
    });
}

/// Looks the repository of `folder` up on a worker thread: it runs git.
fn look_up_folder(ctx: &egui::Context, state: &mut Welcome, folder: PathBuf) {
    let (sender, receiver) = channel();
    state.opening = Some(receiver);
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let _ = sender.send(Some(lookup_folder(folder)));
        ctx.request_repaint();
    });
}

fn lookup_folder(folder: PathBuf) -> FolderLookup {
    let found = find_repository(&folder);
    FolderLookup { folder, found }
}

/// Opens the repository looked up, or says the folder isn't in one.
fn receive(state: &mut Welcome, view: &mut ViewContext) {
    let Some(receiver) = &state.opening else {
        return;
    };
    let Ok(lookup) = receiver.try_recv() else {
        return;
    };
    state.opening = None;

    let Some(lookup) = lookup else { return };
    match lookup.found {
        Some(found) => view.act(Action::OpenRepo(found)),
        None => view.toasts.push(Toast::warning(format!(
            "{} isn't in a git repository",
            lookup.folder.display()
        ))),
    }
}

/// The recent repositories whose folder is gone.
pub fn missing_folders(ids: &[PathBuf]) -> Vec<PathBuf> {
    ids.iter().filter(|id| !id.exists()).cloned().collect()
}

/// The folder's own name, the whole path for a root.
pub fn folder_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_folders_gone_from_the_disk_are_missing() {
        let existing = std::env::temp_dir();
        let gone = existing.join("gitgud-welcome-test-no-such-folder");
        assert_eq!(missing_folders(&[existing, gone.clone()]), [gone]);
    }

    #[test]
    fn a_repository_is_named_after_its_folder() {
        assert_eq!(folder_name(Path::new("/home/me/projects/gitgud")), "gitgud");
        assert_eq!(
            folder_name(Path::new("/home/me/projects/gitgud/")),
            "gitgud"
        );
        assert_eq!(folder_name(Path::new("/")), "/");
    }

    #[test]
    fn a_folder_outside_a_repository_is_not_found() {
        let lookup = lookup_folder(PathBuf::from("/"));
        assert_eq!(lookup.found, None);
    }
}
