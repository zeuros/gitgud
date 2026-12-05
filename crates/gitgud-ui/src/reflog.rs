//! Easter egg: the Konami code summons Lord Reflog, who strikes the window down until the player rests at the
//! bonfire.

use egui::{
    Align2, Color32, ColorImage, FontId, Id, Order, Pos2, Rect, Sense, TextureHandle,
    TextureOptions, Vec2,
};

const KONAMI_CODE: [egui::Key; 10] = {
    use egui::Key::*;
    [
        ArrowUp, ArrowUp, ArrowDown, ArrowDown, ArrowLeft, ArrowRight, ArrowLeft, ArrowRight, B, A,
    ]
};

const LORD_IMAGE: &[u8] = include_bytes!("../assets/images/lord-reflog.webp");
const BONFIRE_IMAGE: &[u8] = include_bytes!("../assets/images/bonfire-still.png");

// The timeline, in seconds after the code is entered.
const RISE_AT: f32 = 0.2;
const CAST_AT: f32 = 1.6;
const LEAVE_AT: f32 = 4.2;
const DIED_AT: f32 = 4.6;
const BUTTON_AT: f32 = 6.4;
/// When everything has stopped moving.
const STILL_AT: f32 = DIED_AT + 6.0;

const SPEECH: &str = "Every commit you abandoned… I remember.";

#[derive(Default)]
pub struct LordReflog {
    recent_keys: Vec<egui::Key>,
    /// When the code was entered, in egui's time.
    summoned_at: Option<f64>,
    textures: Option<[TextureHandle; 2]>,
}

/// What the overlay looks like at one moment.
#[derive(Debug, PartialEq)]
struct Scene {
    dim_alpha: f32,
    flash_alpha: f32,
    /// How far below its resting place the lord is, in its own heights.
    lord_offset: f32,
    lord_float_px: f32,
    lord_opacity: f32,
    lord_scale: f32,
    speech_opacity: f32,
    died_opacity: f32,
    died_scale: f32,
    button_opacity: f32,
}

/// Remembers the keys pressed this frame; summons the lord when they end the Konami code.
pub fn listen(ui: &egui::Ui, state: &mut LordReflog) {
    if state.summoned_at.is_some() {
        return;
    }
    let (keys, time) = ui.input(|input| {
        let keys: Vec<egui::Key> = input
            .events
            .iter()
            .filter_map(|event| match event {
                egui::Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    ..
                } => Some(*key),
                _ => None,
            })
            .collect();
        (keys, input.time)
    });
    for key in keys {
        if push_key(&mut state.recent_keys, key) {
            state.summoned_at = Some(time);
        }
    }
}

/// Adds a key to the recent ones; true when they spell the code, which starts over.
fn push_key(recent_keys: &mut Vec<egui::Key>, key: egui::Key) -> bool {
    recent_keys.push(key);
    if recent_keys.len() > KONAMI_CODE.len() {
        recent_keys.remove(0);
    }
    let entered = recent_keys[..] == KONAMI_CODE;
    if entered {
        recent_keys.clear();
    }
    entered
}

/// Draws the overlay above everything while summoned; it takes the clicks under it.
pub fn show(ui: &egui::Ui, state: &mut LordReflog) {
    let Some(summoned_at) = state.summoned_at else {
        return;
    };
    let ctx = ui.ctx();
    let elapsed = (ctx.input(|input| input.time) - summoned_at) as f32;
    if elapsed < STILL_AT {
        ctx.request_repaint();
    }
    let [lord, bonfire] = state
        .textures
        .get_or_insert_with(|| {
            [
                load_texture(ctx, "lord_reflog", LORD_IMAGE),
                load_texture(ctx, "bonfire", BONFIRE_IMAGE),
            ]
        })
        .clone();
    let scene = scene_at(elapsed);
    let screen = ctx.content_rect();

    egui::Area::new(Id::unique("lord_reflog"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            ui.allocate_rect(screen, Sense::click_and_drag());
            let painter = ui.painter();
            painter.rect_filled(
                screen,
                0.0,
                Color32::from_black_alpha(alpha(scene.dim_alpha)),
            );
            let violet = Color32::from_rgb(139, 92, 246);
            painter.rect_filled(screen, 0.0, violet.gamma_multiply(scene.flash_alpha));

            if scene.lord_opacity > 0.0 {
                let height = screen.height() * 0.8 * scene.lord_scale;
                let size = Vec2::new(height * 1024.0 / 1536.0, height);
                let bottom = screen.bottom() + screen.height() * 0.8 * scene.lord_offset
                    - scene.lord_float_px;
                let lord_rect = Rect::from_center_size(
                    Pos2::new(screen.center().x, bottom - size.y / 2.0),
                    size,
                );
                let tint = Color32::WHITE.gamma_multiply(scene.lord_opacity);
                painter.image(lord.id(), lord_rect, unit_uv(), tint);
                painter.text(
                    Pos2::new(lord_rect.center().x, lord_rect.top() + 0.02 * height),
                    Align2::CENTER_BOTTOM,
                    SPEECH,
                    FontId::proportional(22.0),
                    Color32::from_rgb(221, 214, 254)
                        .gamma_multiply(scene.speech_opacity * scene.lord_opacity),
                );
            }

            if scene.died_opacity > 0.0 {
                let band =
                    Rect::from_center_size(screen.center(), Vec2::new(screen.width(), 160.0));
                painter.rect_filled(
                    band,
                    0.0,
                    Color32::from_black_alpha(alpha(0.85 * scene.died_opacity)),
                );
                painter.text(
                    screen.center(),
                    Align2::CENTER_CENTER,
                    "YOU DIED",
                    FontId::proportional(96.0 * scene.died_scale),
                    Color32::from_rgb(165, 28, 28).gamma_multiply(scene.died_opacity),
                );
            }

            if scene.button_opacity > 0.0 {
                let button_rect = Rect::from_center_size(
                    screen.center() + Vec2::new(0.0, 130.0),
                    Vec2::new(220.0, 44.0),
                );
                let gold = Color32::from_rgb(243, 200, 107).gamma_multiply(scene.button_opacity);
                ui.set_opacity(scene.button_opacity);
                let button = egui::Button::image_and_text(
                    egui::Image::new(&bonfire).fit_to_exact_size(Vec2::new(16.0, 24.0)),
                    egui::RichText::new("Rest at bonfire")
                        .size(16.0)
                        .color(gold),
                )
                .fill(Color32::from_black_alpha(150))
                .stroke(egui::Stroke::new(1.0, gold.gamma_multiply(0.5)));
                let clickable = elapsed >= BUTTON_AT;
                if ui.put(button_rect, button).clicked() && clickable {
                    state.summoned_at = None;
                }
            }
        });
}

fn scene_at(elapsed: f32) -> Scene {
    let rise = ease_out_back(progress(elapsed, RISE_AT, 1.4));
    let leave = progress(elapsed, LEAVE_AT, 0.8);
    let float_seconds = elapsed - (RISE_AT + 1.4);
    let lord_float_px = if (0.0..2.4).contains(&float_seconds) {
        12.0 * (float_seconds * std::f32::consts::PI / 1.2).sin().powi(2)
    } else {
        0.0
    };
    let flash = progress(elapsed, CAST_AT, 0.5);
    Scene {
        dim_alpha: 0.45 * progress(elapsed, 0.0, 0.6),
        flash_alpha: if elapsed >= CAST_AT {
            0.45 * (1.0 - flash)
        } else {
            0.0
        },
        lord_offset: 1.0 - rise - 0.15 * leave * leave,
        lord_float_px,
        lord_opacity: 1.0 - leave * leave,
        lord_scale: 1.0 - 0.1 * leave * leave,
        speech_opacity: progress(elapsed, RISE_AT + 1.2, 0.6),
        died_opacity: progress(elapsed, DIED_AT, 1.5),
        died_scale: 1.0 + 0.08 * (1.0 - (1.0 - progress(elapsed, DIED_AT, 6.0)).powi(2)),
        button_opacity: progress(elapsed, BUTTON_AT, 0.8),
    }
}

/// How far, from 0 to 1, an animation starting at `start` and lasting `duration` is at `elapsed`.
fn progress(elapsed: f32, start: f32, duration: f32) -> f32 {
    ((elapsed - start) / duration).clamp(0.0, 1.0)
}

/// Overshoots a little before settling, like the rise's cubic-bezier.
fn ease_out_back(t: f32) -> f32 {
    let overshoot = 1.2;
    let shifted = t - 1.0;
    1.0 + (overshoot + 1.0) * shifted.powi(3) + overshoot * shifted.powi(2)
}

fn alpha(opacity: f32) -> u8 {
    (opacity.clamp(0.0, 1.0) * 255.0).round() as u8
}

fn unit_uv() -> Rect {
    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0))
}

fn load_texture(ctx: &egui::Context, name: &str, bytes: &[u8]) -> TextureHandle {
    let rgba = image::load_from_memory(bytes)
        .expect("bundled image decodes")
        .to_rgba8();
    let image = ColorImage::from_rgba_unmultiplied(
        [rgba.width() as usize, rgba.height() as usize],
        rgba.as_raw(),
    );
    ctx.load_texture(name, image, TextureOptions::LINEAR)
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Key;

    #[test]
    fn the_konami_code_summons_the_lord_once() {
        let mut recent_keys = Vec::new();
        assert!(!push_key(&mut recent_keys, Key::ArrowUp));
        let summoned: Vec<bool> = KONAMI_CODE
            .iter()
            .map(|key| push_key(&mut recent_keys, *key))
            .collect();
        assert_eq!(summoned.iter().filter(|summoned| **summoned).count(), 1);
        assert!(summoned[9]);
        assert!(recent_keys.is_empty());
    }

    #[test]
    fn a_wrong_key_breaks_the_code() {
        let mut recent_keys = Vec::new();
        for key in &KONAMI_CODE[..9] {
            push_key(&mut recent_keys, *key);
        }
        assert!(!push_key(&mut recent_keys, Key::C));
        assert!(!push_key(&mut recent_keys, Key::A));
    }

    #[test]
    fn the_lord_rises_leaves_then_the_player_dies() {
        let start = scene_at(0.0);
        assert_eq!(start.lord_offset, 1.0);
        assert_eq!(start.died_opacity, 0.0);

        let risen = scene_at(3.0);
        assert!(risen.lord_offset.abs() < 1e-6);
        assert_eq!(risen.lord_opacity, 1.0);
        assert_eq!(risen.speech_opacity, 1.0);
        assert_eq!(risen.dim_alpha, 0.45);
        assert_eq!(risen.flash_alpha, 0.0);

        let gone = scene_at(5.0);
        assert_eq!(gone.lord_opacity, 0.0);
        assert!(gone.died_opacity > 0.0);
        assert_eq!(gone.button_opacity, 0.0);

        let still = scene_at(STILL_AT);
        assert_eq!(still.died_opacity, 1.0);
        assert_eq!(still.button_opacity, 1.0);
        assert!((still.died_scale - 1.08).abs() < 1e-6);
    }
}
