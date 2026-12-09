//! The little fire at the title bar's left, as in 2.x: still, animated on hover and while git runs.

use std::io::Cursor;

use egui::{ColorImage, Rect, Sense, TextureHandle, TextureOptions, Ui, pos2, vec2};
use image::AnimationDecoder;
use image::codecs::webp::WebPDecoder;

const STILL_IMAGE: &[u8] = include_bytes!("../../assets/images/bonfire-still.png");
const ANIMATED_IMAGE: &[u8] = include_bytes!("../../assets/images/bonfire.webp");
pub const HEIGHT: f32 = 30.0;
const BOUNCE_HEIGHT: f32 = 3.0;
const BOUNCE_SECONDS: f64 = 0.6;

/// The fire's textures, decoded on first use.
#[derive(Default)]
pub struct Bonfire {
    still: Option<TextureHandle>,
    /// Each frame with how long it shows, in seconds.
    frames: Option<Vec<(TextureHandle, f64)>>,
}

impl Bonfire {
    /// The fire's width at [`HEIGHT`].
    pub fn width(&mut self, ctx: &egui::Context) -> f32 {
        let [width, height] = self.still(ctx).size();
        HEIGHT * width as f32 / height.max(1) as f32
    }

    fn still(&mut self, ctx: &egui::Context) -> &TextureHandle {
        self.still.get_or_insert_with(|| {
            let rgba = image::load_from_memory(STILL_IMAGE)
                .expect("bundled image decodes")
                .to_rgba8();
            texture(ctx, "bonfire_still", 0, &rgba)
        })
    }

    fn frames(&mut self, ctx: &egui::Context) -> &[(TextureHandle, f64)] {
        self.frames.get_or_insert_with(|| {
            let frames = WebPDecoder::new(Cursor::new(ANIMATED_IMAGE))
                .and_then(|decoder| decoder.into_frames().collect_frames())
                .unwrap_or_default();
            frames
                .iter()
                .enumerate()
                .map(|(index, frame)| {
                    let (numerator_ms, denominator) = frame.delay().numer_denom_ms();
                    let seconds = f64::from(numerator_ms) / f64::from(denominator.max(1)) / 1000.0;
                    let texture = texture(ctx, "bonfire_frame", index, frame.buffer());
                    (texture, seconds.max(0.02))
                })
                .collect()
        })
    }

    /// Draws the fire with its left edge at `left`, centered on `center_y`; returns its rect.
    pub fn show(&mut self, ui: &mut Ui, left: f32, center_y: f32, is_refreshing: bool) -> Rect {
        let ctx = ui.ctx().clone();
        let size = vec2(self.width(&ctx), HEIGHT);
        // Its visual weight (logs, flame body) is in its lower half.
        let rect = Rect::from_min_size(pos2(left, center_y - HEIGHT / 2.0 - 3.0), size);
        let response = ui
            .interact(rect, egui::Id::NULL.with("bonfire"), Sense::hover())
            .on_hover_text(format!("GitGud v{}", env!("CARGO_PKG_VERSION")));
        let playing = response.hovered() || is_refreshing;

        let time = ctx.input(|input| input.time);
        let (texture_id, offset_y) = if playing {
            ctx.request_repaint();
            let bounce = (1.0 - (time / BOUNCE_SECONDS * std::f64::consts::TAU).cos()) / 2.0;
            let texture_id = frame_at(self.frames(&ctx), time).unwrap_or(self.still(&ctx).id());
            (texture_id, -BOUNCE_HEIGHT * bounce as f32)
        } else {
            (self.still(&ctx).id(), 0.0)
        };
        ui.painter().image(
            texture_id,
            rect.translate(vec2(0.0, offset_y)),
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
        rect
    }
}

/// The frame showing `time` seconds into the looping animation.
fn frame_at(frames: &[(TextureHandle, f64)], time: f64) -> Option<egui::TextureId> {
    let total_seconds: f64 = frames.iter().map(|(_, seconds)| seconds).sum();
    if total_seconds <= 0.0 {
        return None;
    }
    let mut remaining = time.rem_euclid(total_seconds);
    for (texture, seconds) in frames {
        if remaining < *seconds {
            return Some(texture.id());
        }
        remaining -= seconds;
    }
    frames.last().map(|(texture, _)| texture.id())
}

fn texture(
    ctx: &egui::Context,
    name: &str,
    index: usize,
    rgba: &image::RgbaImage,
) -> TextureHandle {
    let image = ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    );
    ctx.load_texture(format!("{name}_{index}"), image, TextureOptions::LINEAR)
}
