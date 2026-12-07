//! The welcome screen and the new-tab page: open or reopen a repository, over 2.x's bonfire art.

mod art;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use egui::{
    Align2, Button, Color32, CornerRadius, FontFamily, FontId, Frame, Id, Margin, Rect, RichText,
    Sense, Stroke, Ui, pos2, vec2,
};
use gitgud_core::repos::{Action, FoundRepository, find_repository};

use crate::app::ViewContext;
use crate::dialogs::Dialog;
use crate::dialogs::clone_repo::CloneRepo;
use crate::toasts::Toast;
use crate::{fonts, theme};
use art::{EMBER, PANEL, TEXT};

const CONTENT_WIDTH: f32 = 420.0;
const TITLE_SIZE: f32 = 72.0;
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
    art: art::Art,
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

    art::paint(ui, &mut state.art, ui.max_rect());
    let width = CONTENT_WIDTH.min(ui.available_width() - 32.0);
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.18).min(160.0));
        title(ui);
        ui.add_space(28.0);

        let is_opening = state.opening.is_some();
        let mut open_clicked = false;
        let mut clone_clicked = false;
        let buttons_width = 2.0 * 150.0 + 20.0;
        ui.allocate_ui(vec2(buttons_width, 44.0), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 20.0;
                open_clicked = ui
                    .add_enabled(!is_opening, ember_button(fonts::FOLDER_OPEN, "Open"))
                    .on_hover_text("Open a repository's folder")
                    .clicked();
                clone_clicked = ui
                    .add(ember_button(CLOUD_DOWNLOAD, "Clone"))
                    .on_hover_text("Clone a repository from a URL")
                    .clicked();
            });
        });
        if open_clicked {
            pick_folder(ui.ctx(), state);
        }
        if clone_clicked {
            view.open_dialog(Dialog::CloneRepo(CloneRepo::default()));
        }
        ui.add_space(32.0);

        if !view.repos.recent_repo_ids().is_empty() {
            ui.allocate_ui(vec2(width, 0.0), |ui| {
                Frame::new()
                    .fill(PANEL)
                    .stroke(Stroke::new(1.0, ember(0.28)))
                    .corner_radius(8)
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| recent_list(ui, state, view, width - 24.0));
            });
        }
    });
}

/// The recent repositories under their header: a click opens one, the cross forgets it.
fn recent_list(ui: &mut Ui, state: &mut Welcome, view: &mut ViewContext, width: f32) {
    let repos = view.repos;
    let recent_ids = repos.recent_repo_ids();
    ui.vertical(|ui| {
        ui.label(
            RichText::new("RECENT REPOSITORIES")
                .small()
                .strong()
                .color(Color32::from_rgba_unmultiplied(255, 165, 80, 191)),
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
                painter.rect_filled(rect, 6, Color32::from_white_alpha(15));
            }

            let text_left = rect.left() + 12.0;
            painter.text(
                pos2(text_left, rect.top() + 7.0),
                Align2::LEFT_TOP,
                folder_name(id),
                FontId::new(theme::BODY_SIZE, FontFamily::Name(fonts::SEMIBOLD.into())),
                TEXT,
            );
            painter.text(
                pos2(text_left, rect.bottom() - 7.0),
                Align2::LEFT_BOTTOM,
                id.display().to_string(),
                FontId::proportional(12.0),
                muted_text(),
            );
            if response.hovered() || remove.hovered() {
                if remove.hovered() {
                    painter.circle_filled(
                        remove_rect.center(),
                        REMOVE_SIZE / 2.0,
                        Color32::from_white_alpha(15),
                    );
                }
                painter.text(
                    remove_rect.center(),
                    Align2::CENTER_CENTER,
                    fonts::CLOSE,
                    FontId::proportional(11.0),
                    muted_text(),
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

const CLOUD_DOWNLOAD: &str = "\u{f0ed}";

/// "GitGud" in cream, over an orange glow.
fn title(ui: &mut Ui) {
    let font = FontId::new(TITLE_SIZE, FontFamily::Name(fonts::BOLD.into()));
    let galley = ui.painter().layout_no_wrap("GITGUD".into(), font, TEXT);
    let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
    let painter = ui.painter();
    for (radius, alpha) in [(6.0, 40), (3.0, 70), (1.5, 110)] {
        for step in 0..8 {
            let angle = step as f32 / 8.0 * std::f32::consts::TAU;
            let offset = vec2(angle.cos(), angle.sin()) * radius;
            painter.galley_with_override_text_color(
                rect.min + offset,
                galley.clone(),
                Color32::from_rgba_unmultiplied(255, 110, 30, alpha),
            );
        }
    }
    painter.galley(rect.min, galley, TEXT);
}

/// 2.x's night-blue button with an ember border.
fn ember_button(icon: &str, label: &str) -> Button<'static> {
    Button::new(
        RichText::new(format!("{icon}  {label}"))
            .size(16.0)
            .color(TEXT),
    )
    .fill(PANEL)
    .stroke(Stroke::new(1.5, ember(0.58)))
    .corner_radius(CornerRadius::same(5))
    .min_size(vec2(150.0, 44.0))
}

fn ember(alpha: f32) -> Color32 {
    let [red, green, blue, _] = EMBER.to_array();
    Color32::from_rgba_unmultiplied(red, green, blue, (alpha * 255.0) as u8)
}

fn muted_text() -> Color32 {
    let [red, green, blue, _] = TEXT.to_array();
    Color32::from_rgba_unmultiplied(red, green, blue, 150)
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
mod tests;
