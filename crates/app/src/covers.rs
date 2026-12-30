//! The pictures for Steam: a game's, made out of the port's own screenshot and the game's name, and the launcher's
//! with its icon.

use egui::epaint::text::{FontDefinitions, Fonts, TextOptions};
use egui::{Color32, Vec2, vec2};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use image::{DynamicImage, Rgba, RgbaImage};
use launcher_core::branding::NAME;
use launcher_core::catalog::Port;
use launcher_core::steam::Art;

use crate::art::{cover, own_icon};
use crate::theme::bold;

/// Words in the launcher's own font, white on nothing, in as many lines as they need.
fn written(fonts: &mut Fonts, text: &str, size: f32, width: f32) -> RgbaImage {
    let galley = fonts.with_pixels_per_point(1.0).layout(text.to_owned(), bold(size), Color32::WHITE, width);
    let letters = fonts.image();
    let mut out = RgbaImage::new(galley.size().x.ceil() as u32 + 4, galley.size().y.ceil() as u32 + 4);
    for row in &galley.rows {
        for g in &row.glyphs {
            let (uv, at) = (g.uv_rect, row.pos + g.pos.to_vec2() + g.uv_rect.offset);
            for y in 0..uv.max[1].saturating_sub(uv.min[1]) {
                for x in 0..uv.max[0].saturating_sub(uv.min[0]) {
                    let seen = letters[(usize::from(uv.min[0] + x), usize::from(uv.min[1] + y))].a();
                    let (px, py) = (at.x.round() as i64 + i64::from(x) + 2, at.y.round() as i64 + i64::from(y) + 2);
                    if seen > 0 && px >= 0 && py >= 0 && px < i64::from(out.width()) && py < i64::from(out.height()) {
                        let p = out.get_pixel_mut(px as u32, py as u32);
                        *p = Rgba([255, 255, 255, p[3].max(seen)]);
                    }
                }
            }
        }
    }
    out
}

/// The part of a picture that fills a size, around a point of it.
fn filled(picture: &DynamicImage, size: Vec2, focus: [f32; 2]) -> RgbaImage {
    let whole = vec2(picture.width() as f32, picture.height() as f32);
    let part = cover(whole, size, focus);
    let of = |v: f32, all: f32| (v * all).round() as u32;
    picture.crop_imm(of(part.left(), whole.x), of(part.top(), whole.y), of(part.width(), whole.x).max(1), of(part.height(), whole.y).max(1)).resize_exact(size.x as u32, size.y as u32, FilterType::CatmullRom).into_rgba8()
}

/// Darker towards its lower edge, where the name is.
fn darker(picture: &mut RgbaImage, from: f32) {
    let high = picture.height() as f32;
    for (_, y, p) in picture.enumerate_pixels_mut() {
        let t = ((y as f32 / high - from) / (1.0 - from)).clamp(0.0, 1.0);
        let keep = 1.0 - 0.8 * t * t * (3.0 - 2.0 * t);
        for c in &mut p.0[..3] {
            *c = (f32::from(*c) * keep) as u8;
        }
    }
}

fn jpeg(picture: RgbaImage) -> Vec<u8> {
    let mut out = Vec::new();
    let done = JpegEncoder::new_with_quality(&mut out, 90).encode_image(&DynamicImage::ImageRgba8(picture).into_rgb8());
    if done.is_ok() { out } else { Vec::new() }
}

fn letters(fonts: FontDefinitions) -> Fonts {
    Fonts::new(TextOptions { max_texture_side: 4096, ..TextOptions::default() }, fonts)
}

/// A name alone, for where Steam puts it on the picture by itself.
fn logo(fonts: &mut Fonts, name: &str) -> Option<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    written(fonts, name, 110.0, 1000.0).write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// The launcher's own: its icon and its name on the icon's dark ground.
pub fn of_launcher(fonts: FontDefinitions) -> Option<Art> {
    const TOP: [f32; 3] = [30.0, 36.0, 48.0];
    const BOTTOM: [f32; 3] = [11.0, 14.0, 20.0];
    let ground = |w: u32, h: u32| {
        RgbaImage::from_fn(w, h, |_, y| {
            let t = y as f32 / h as f32;
            let [r, g, b] = std::array::from_fn(|i| (TOP[i] + (BOTTOM[i] - TOP[i]) * t).round() as u8);
            Rgba([r, g, b, 255])
        })
    };
    let mut fonts = letters(fonts);
    let put = |on: &mut RgbaImage, what: &RgbaImage, x: u32, y: u32| image::imageops::overlay(on, what, i64::from(x), i64::from(y));

    let mut upright = ground(600, 900);
    put(&mut upright, &own_icon(360), 120, 170);
    let name = written(&mut fonts, NAME, 72.0, 510.0);
    put(&mut upright, &name, 44, 900 - name.height() - 48);

    let mut wide = ground(920, 430);
    put(&mut wide, &own_icon(250), 60, 90);
    let name = written(&mut fonts, NAME, 72.0, 500.0);
    put(&mut wide, &name, 360, (430 - name.height()) / 2);

    let mut hero = ground(1920, 620);
    put(&mut hero, &own_icon(380), 1260, 120);
    Some(Art { cover: jpeg(upright), wide: jpeg(wide), hero: jpeg(hero), logo: logo(&mut fonts, NAME)? })
}

pub fn of(port: &Port, fonts: FontDefinitions) -> Option<Art> {
    let p = port.art.picture.as_ref()?;
    let whole = image::load_from_memory(port.art_file(&p.file)?).ok()?;
    let mut fonts = letters(fonts);
    let point = p.small.unwrap_or(p.focus);

    let mut upright = filled(&whole, vec2(600.0, 900.0), point);
    darker(&mut upright, 0.5);
    let name = written(&mut fonts, &port.game, 72.0, 510.0);
    image::imageops::overlay(&mut upright, &name, 44, 900 - i64::from(name.height()) - 48);

    let mut wide = filled(&whole, vec2(920.0, 430.0), p.focus);
    darker(&mut wide, 0.35);
    let name = written(&mut fonts, &port.game, 58.0, 840.0);
    image::imageops::overlay(&mut wide, &name, 38, 430 - i64::from(name.height()) - 30);

    Some(Art { cover: jpeg(upright), wide: jpeg(wide), hero: jpeg(filled(&whole, vec2(1920.0, 620.0), p.focus)), logo: logo(&mut fonts, &port.game)? })
}
