//! Authors' pictures, fetched once per email off the UI thread; their identicon meanwhile and when they have none.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use egui::{Color32, ColorImage, Rect, Sense, TextureHandle, TextureOptions, pos2, vec2};
use gitgud_core::avatar::{MissingAvatars, avatar_url, fetch_avatar, identicon};
use gitgud_core::persistence::JsonFile;
use gitgud_git::commit::CommitIdentity;

const MISSING_AVATARS_FILE_NAME: &str = "missing_avatars.json";
/// The identicon's share of the disc, so its corners stay inside.
const IDENTICON_SCALE: f32 = 0.6;

enum Fetched {
    Picture(ColorImage),
    /// The URL answered 404.
    Missing,
    /// Offline or undecodable: tried again next run.
    Failed,
}

enum Picture {
    Fetching(Receiver<Fetched>),
    Found(TextureHandle),
    None,
}

#[derive(Default)]
struct Avatars {
    by_email: HashMap<String, Picture>,
    missing: MissingAvatars,
    file: Option<JsonFile>,
    is_loaded: bool,
}

type SharedAvatars = Arc<Mutex<Avatars>>;

impl Avatars {
    /// The email's picture once fetched; starts fetching it the first time.
    fn picture(&mut self, ctx: &egui::Context, email: &str) -> Option<TextureHandle> {
        if !self.is_loaded {
            self.is_loaded = true;
            self.file = JsonFile::in_config_dir(MISSING_AVATARS_FILE_NAME);
            if let Some(file) = &mut self.file {
                self.missing = file.load();
            }
        }
        let url = avatar_url(email);
        let picture = match self.by_email.remove(email) {
            Some(Picture::Fetching(receiver)) => match receiver.try_recv() {
                Ok(fetched) => self.found(ctx, email, &url, fetched),
                Err(_) => Picture::Fetching(receiver),
            },
            Some(picture) => picture,
            None if self.missing.is_missing(&url, SystemTime::now()) => Picture::None,
            None => Picture::Fetching(fetch(ctx, url)),
        };
        let texture = match &picture {
            Picture::Found(texture) => Some(texture.clone()),
            _ => None,
        };
        self.by_email.insert(email.to_string(), picture);
        texture
    }

    fn found(&mut self, ctx: &egui::Context, email: &str, url: &str, fetched: Fetched) -> Picture {
        match fetched {
            Fetched::Picture(image) => Picture::Found(ctx.load_texture(
                format!("avatar_{email}"),
                image,
                TextureOptions::LINEAR,
            )),
            Fetched::Missing => {
                self.missing.remember(url, SystemTime::now());
                if let Some(file) = &mut self.file {
                    let _ = file.save(&self.missing);
                }
                Picture::None
            }
            Fetched::Failed => Picture::None,
        }
    }
}

fn fetch(ctx: &egui::Context, url: String) -> Receiver<Fetched> {
    let (sender, receiver) = channel();
    let repaint_ctx = ctx.clone();
    std::thread::spawn(move || {
        let fetched = match fetch_avatar(&url) {
            Ok(Some(bytes)) => decode(&bytes).map_or(Fetched::Failed, Fetched::Picture),
            Ok(None) => Fetched::Missing,
            Err(_) => Fetched::Failed,
        };
        let _ = sender.send(fetched);
        repaint_ctx.request_repaint();
    });
    receiver
}

fn decode(bytes: &[u8]) -> Option<ColorImage> {
    let rgba = image::load_from_memory(bytes).ok()?.to_rgba8();
    Some(ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    ))
}

fn shared_avatars(ctx: &egui::Context) -> SharedAvatars {
    ctx.data_mut(|data| {
        data.get_temp_mut_or_insert_with(egui::Id::NULL.with("avatars"), SharedAvatars::default)
            .clone()
    })
}

/// The email's picture once fetched; fetching starts the first time it's asked.
pub fn picture(ctx: &egui::Context, email: &str) -> Option<TextureHandle> {
    let avatars = shared_avatars(ctx);
    let mut avatars = avatars.lock().ok()?;
    avatars.picture(ctx, email)
}

/// A disc with the identity's picture, or its identicon.
pub fn avatar(ui: &mut egui::Ui, identity: &CommitIdentity, size: f32) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    match picture(ui.ctx(), &identity.email) {
        Some(texture) => {
            egui::Image::from_texture(&texture)
                .corner_radius(size / 2.0)
                .paint_at(ui, rect);
        }
        None => paint_identicon(ui, &identity.email, rect),
    }
    response
}

fn paint_identicon(ui: &egui::Ui, email: &str, rect: Rect) {
    let identicon = identicon(email);
    let [red, green, blue] = identicon.rgb;
    let color = Color32::from_rgb(red, green, blue);
    let painter = ui.painter();
    painter.circle_filled(
        rect.center(),
        rect.width() / 2.0,
        color.gamma_multiply(0.18),
    );
    let cell_size = rect.width() * IDENTICON_SCALE / 5.0;
    let origin = rect.center() - vec2(cell_size * 2.5, cell_size * 2.5);
    for (row, cells) in identicon.cells.iter().enumerate() {
        for (column, is_filled) in cells.iter().enumerate() {
            if *is_filled {
                let min = origin + vec2(column as f32, row as f32) * cell_size;
                let cell = Rect::from_min_size(pos2(min.x, min.y), vec2(cell_size, cell_size));
                painter.rect_filled(cell, 0.0, color);
            }
        }
    }
}
