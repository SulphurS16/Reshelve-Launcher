//! Pictures: the ground of a port's card in its own colours, its logo, and how they are kept.

use std::collections::HashMap;

use egui::{Color32, ColorImage, Rect, TextureHandle, TextureOptions, Vec2, pos2};
use launcher_core::catalog::{Colour, Port};

/// The size a card's ground is drawn at. It is soft, so it stretches without harm.
const GROUND: [usize; 2] = [640, 360];

#[derive(Default)]
pub struct Art {
    kept: HashMap<String, Option<TextureHandle>>,
}

impl Art {
    /// The ground: the port's two colours from top to bottom, and its light in the middle.
    pub fn ground(&mut self, ctx: &egui::Context, port: &Port) -> TextureHandle {
        let key = format!("{}/ground", port.id);
        let made = self.kept.entry(key.clone()).or_insert_with(|| Some(ctx.load_texture(key, draw_ground(port), TextureOptions::LINEAR)));
        made.clone().expect("a ground is always drawn")
    }

    pub fn logo(&mut self, ctx: &egui::Context, port: &Port) -> Option<TextureHandle> {
        let name = port.art.logo.as_ref()?;
        let key = format!("{}/{name}", port.id);
        self.kept
            .entry(key.clone())
            .or_insert_with(|| {
                let picture = read(port.art_file(name)?).inspect_err(|e| log::warn!("{key} can't be shown: {e}")).ok()?;
                Some(ctx.load_texture(key, picture, TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear))))
            })
            .clone()
    }
}

/// Reads a picture. The size is checked before it is unpacked, so a bad file can't fill the memory.
pub fn read(bytes: &[u8]) -> Result<ColorImage, image::ImageError> {
    let mut r = image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(8192), Some(8192), Some(256 << 20));
    r.limits(limits);
    let i = r.decode()?.into_rgba8();
    Ok(ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()))
}

fn draw_ground(port: &Port) -> ColorImage {
    let [w, h] = GROUND;
    let part = |c: Colour| c.0.map(f32::from);
    let (top, bottom, glow) = (part(port.art.ground[0]), part(port.art.ground[1]), part(port.art.glow));
    let mut noise = 0x2545_f491_u32;
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let (u, v) = (x as f32 / w as f32, y as f32 / h as f32);
            let down = v.powf(0.85);
            // Wider than high, a little above the middle, and gone well before the edges.
            let far = (((u - 0.5) / 0.46).powi(2) + ((v - 0.46) / 0.62).powi(2)).sqrt();
            let light = (1.0 - far).max(0.0).powf(1.7) * 0.5;
            let edge = 1.0 - 0.35 * ((u - 0.5).abs() * 2.0).powf(3.0);
            // A grain too fine to see keeps the soft change from showing in steps.
            noise ^= noise << 13;
            noise ^= noise >> 17;
            noise ^= noise << 5;
            let grain = (noise & 0xff) as f32 / 255.0 - 0.5;
            let c: [u8; 3] = std::array::from_fn(|i| {
                let ground = (top[i] + (bottom[i] - top[i]) * down) * edge;
                (ground + (glow[i] - ground) * light + grain * 1.6).round().clamp(0.0, 255.0) as u8
            });
            pixels.push(Color32::from_rgb(c[0], c[1], c[2]));
        }
    }
    ColorImage::new([w, h], pixels)
}

/// The part of a picture that fills a space without being stretched.
pub fn cover(picture: Vec2, space: Vec2) -> Rect {
    let (a, b) = (picture.x / picture.y, space.x / space.y);
    let (w, h) = if a > b { (b / a, 1.0) } else { (1.0, a / b) };
    Rect::from_center_size(pos2(0.5, 0.5), Vec2::new(w, h))
}

/// The largest place for a picture inside a space, in its middle.
pub fn fit(picture: Vec2, space: Rect) -> Rect {
    let k = (space.width() / picture.x).min(space.height() / picture.y);
    Rect::from_center_size(space.center(), picture * k)
}
