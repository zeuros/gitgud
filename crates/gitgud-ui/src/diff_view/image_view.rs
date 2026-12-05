//! An image's two versions, side by side.

use egui::{Align, ColorImage, Layout, TextureHandle, TextureOptions, Vec2};

use crate::theme;

/// One version of an image, decoded off the UI thread.
pub struct ImageSide {
    /// `None` when the file doesn't exist on that side or can't be decoded.
    pub image: Option<ColorImage>,
    pub byte_size: usize,
}

/// Decodes an image's bytes; empty bytes are a missing file.
pub fn decode(bytes: &[u8]) -> ImageSide {
    let image = (!bytes.is_empty())
        .then(|| image::load_from_memory(bytes).ok())
        .flatten()
        .map(|image| {
            let rgba = image.to_rgba8();
            ColorImage::from_rgba_unmultiplied(
                [rgba.width() as usize, rgba.height() as usize],
                rgba.as_raw(),
            )
        });
    ImageSide {
        image,
        byte_size: bytes.len(),
    }
}

/// The textures of the images shown, made once per diff generation.
#[derive(Default)]
pub struct ImageView {
    textures: Option<(u64, [Option<TextureHandle>; 2])>,
}

pub fn show(
    ui: &mut egui::Ui,
    state: &mut ImageView,
    before: &ImageSide,
    after: &ImageSide,
    generation: u64,
) {
    if state.textures.as_ref().map(|(shown, _)| *shown) != Some(generation) {
        let texture = |name: &str, side: &ImageSide| {
            side.image.clone().map(|image| {
                ui.ctx().load_texture(
                    format!("diff_{name}_{generation}"),
                    image,
                    TextureOptions::LINEAR,
                )
            })
        };
        state.textures = Some((
            generation,
            [texture("before", before), texture("after", after)],
        ));
    }
    let Some((_, textures)) = &state.textures else {
        return;
    };

    let palette = theme::palette(ui);
    ui.columns(2, |columns| {
        for ((ui, (title, side)), texture) in columns
            .iter_mut()
            .zip([("Before", before), ("After", after)])
            .zip(textures)
        {
            ui.horizontal(|ui| {
                ui.strong(title);
                if let Some(image) = &side.image {
                    ui.weak(format!(
                        "{} × {} · {}",
                        image.size[0],
                        image.size[1],
                        format_size(side.byte_size as u64)
                    ));
                }
            });
            egui::Frame::new()
                .fill(palette.chrome)
                .corner_radius(6)
                .inner_margin(8)
                .show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    ui.with_layout(Layout::top_down(Align::Center), |ui| match texture {
                        Some(texture) => {
                            let fitted = fit(texture.size_vec2(), ui.available_size());
                            ui.add(egui::Image::new((texture.id(), fitted)));
                        }
                        None if side.byte_size == 0 => {
                            ui.weak(if title == "Before" {
                                "Added file"
                            } else {
                                "Deleted file"
                            });
                        }
                        None => {
                            ui.weak("Can't decode this image");
                        }
                    });
                });
        }
    });
}

/// `size` scaled down to fit `available`, never up.
fn fit(size: Vec2, available: Vec2) -> Vec2 {
    let scale = (available.x / size.x).min(available.y / size.y).min(1.0);
    size * scale.max(0.0)
}

/// "245.3 KB".
pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let bytes_f = bytes as f64;
    if bytes_f < KB {
        format!("{bytes} B")
    } else if bytes_f < KB * KB {
        format!("{:.1} KB", bytes_f / KB)
    } else {
        format!("{:.1} MB", bytes_f / KB / KB)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_sizes() {
        assert_eq!(format_size(512), "512 B");
        assert_eq!(format_size(2048), "2.0 KB");
        assert_eq!(format_size(5 * 1024 * 1024 + 300 * 1024), "5.3 MB");
    }

    #[test]
    fn images_shrink_to_fit_but_never_grow() {
        assert_eq!(
            fit(Vec2::new(200.0, 100.0), Vec2::new(100.0, 100.0)),
            Vec2::new(100.0, 50.0)
        );
        assert_eq!(
            fit(Vec2::new(20.0, 10.0), Vec2::new(100.0, 100.0)),
            Vec2::new(20.0, 10.0)
        );
    }

    #[test]
    fn empty_bytes_are_a_missing_image() {
        let side = decode(&[]);
        assert!(side.image.is_none());
        assert_eq!(side.byte_size, 0);
    }
}
