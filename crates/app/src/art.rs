//! Pictures: the ports' screenshots, the player's own, and the small ones of the achievements. They
//! are read and made smaller beside the window, at the size they are shown in. The pages' own are made
//! ahead, so each page has its picture the moment it is opened. A port without a picture has a ground in
//! its own colours instead.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use egui::epaint::{Mesh, RectShape, Vertex, WHITE_UV};
use egui::{Color32, ColorImage, Context, CornerRadius, Painter, Rect, Shape, TextureHandle, TextureOptions, Vec2, pos2, vec2};
use launcher_core::achievements::Piece;
use launcher_core::catalog::{Colour, Picture, Port};

/// The size a ground is drawn at. It is soft, so it stretches without harm.
const GROUND: [usize; 2] = [640, 360];
/// How long the window has to keep its size before pictures are made ahead for it.
const RESTS: f64 = 0.3;
/// Pictures not shown for so many frames are let go.
const FORGET: u64 = 2000;
/// So many bytes of the graphics card's memory the pictures made ahead may take. With more games than that is enough
/// for, a page's picture is made when its game is pointed at.
const AHEAD: u64 = 160 << 20;

/// How many pictures are on their way. A scripted run waits for them before it looks.
pub static LOADING: AtomicUsize = AtomicUsize::new(0);

/// Where a picture comes from.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Source {
    /// A file beside a port's entry in the catalog, by the port and the file's name.
    Entry(String, String),
    File(PathBuf),
    /// Out of the player's own copy of a game.
    Piece(Piece),
}

/// What a picture is shown as. One picture can be several of these at once, each in its own size.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Use {
    /// The top of a page, filled, with what doesn't fit cut off.
    Page,
    /// The same on the first page, one of the games below it there, and one on the page with all of them.
    Large,
    Card,
    Tile,
    /// A card, one of a row, an icon. Filled too.
    Small,
    /// All of it, as large as fits.
    Whole,
}

type Key = (Source, Use);

struct Job {
    key: Key,
    bytes: Option<Arc<[u8]>>,
    space: [u32; 2],
}

struct Ready {
    key: Key,
    space: [u32; 2],
    picture: Option<ColorImage>,
}

#[derive(Default)]
struct Kept {
    texture: Option<TextureHandle>,
    /// The space it was made for, and whether another one is on its way.
    space: [u32; 2],
    coming: bool,
    broken: bool,
    used: u64,
}

pub struct Art {
    kept: HashMap<Key, Kept>,
    grounds: HashMap<String, TextureHandle>,
    ask: Sender<Job>,
    ready: Receiver<Ready>,
    frame: u64,
    /// The size the pages have had since when.
    rests: (Vec2, f64),
    /// The window is drawn by the processor, without a graphics card. There a thin line around a picture costs as much as
    /// the picture, so the small ones do without.
    pub by_processor: bool,
}

impl Art {
    pub fn new(ctx: &Context, by_processor: bool) -> Art {
        let (ask, jobs) = channel::<Job>();
        let (give, ready) = channel();
        let jobs = Arc::new(Mutex::new(jobs));
        for _ in 0..3 {
            let (jobs, give, ctx) = (jobs.clone(), give.clone(), ctx.clone());
            std::thread::spawn(move || {
                loop {
                    let Ok(job) = jobs.lock().unwrap().recv() else { return };
                    let begun = std::time::Instant::now();
                    // A player's picture can be anything, and a bad one must not take the others with it.
                    let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| make(&job))).unwrap_or_else(|_| Err("it is broken".into()));
                    let picture = made.inspect_err(|e| log::warn!("a picture can't be shown: {e}")).ok();
                    if begun.elapsed().as_millis() > 60 {
                        log::debug!("a picture took {} ms", begun.elapsed().as_millis());
                    }
                    if give.send(Ready { key: job.key, space: job.space, picture }).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
            });
        }
        Art { kept: HashMap::new(), grounds: HashMap::new(), ask, ready, frame: 0, rests: (Vec2::ZERO, 0.0), by_processor }
    }

    /// Lets go of every picture. What is shown again comes again.
    pub fn forget(&mut self) {
        self.kept.retain(|_, k| k.coming);
        self.grounds.clear();
    }

    /// Takes in what has become ready. Once a frame, before anything is drawn.
    pub fn take_in(&mut self, ctx: &Context) {
        self.frame += 1;
        while let Ok(r) = self.ready.try_recv() {
            LOADING.fetch_sub(1, Ordering::SeqCst);
            let Some(k) = self.kept.get_mut(&r.key) else { continue };
            (k.coming, k.space) = (false, r.space);
            match r.picture {
                Some(p) => k.texture = Some(ctx.load_texture(format!("{:?}", r.key), p, TextureOptions::LINEAR)),
                None => k.broken = true,
            }
        }
        if self.frame.is_multiple_of(256) {
            self.kept.retain(|_, k| k.coming || k.used + FORGET > self.frame);
        }
    }

    /// The picture for a space of this size. While one for another size is there, that one is shown until
    /// the right one comes.
    pub fn get(&mut self, ctx: &Context, source: &Source, port: Option<&Port>, space: Vec2, as_: Use) -> Option<TextureHandle> {
        let scale = ctx.pixels_per_point();
        // In steps, so a window being resized doesn't ask for a new one at every pixel.
        let step = |v: f32| ((v * scale / 48.0).ceil().max(1.0) * 48.0) as u32;
        let space = [step(space.x), step(space.y)];
        let key = (source.clone(), as_);
        let k = self.kept.entry(key.clone()).or_default();
        k.used = self.frame;
        if k.space != space && !k.coming && !k.broken {
            let bytes = match (source, port) {
                (Source::Entry(_, file), Some(p)) => p.art_file(file).map(Arc::from),
                _ => None,
            };
            k.coming = true;
            LOADING.fetch_add(1, Ordering::SeqCst);
            _ = self.ask.send(Job { key, bytes, space });
        }
        k.texture.clone()
    }

    /// Whether a small picture can't be read.
    pub fn broken(&self, source: &Source) -> bool {
        self.kept.get(&(source.clone(), Use::Small)).is_some_and(|k| k.broken)
    }

    /// A small picture over its place, with round corners. `zoom` above 1 goes closer to its middle.
    pub fn small(&mut self, painter: &Painter, source: &Source, rect: Rect, corners: impl Into<CornerRadius>, zoom: f32, light: f32) {
        if let Some(t) = self.get(painter.ctx(), source, None, rect.size(), Use::Small) {
            let uv = cover(t.resolution_vec2(), rect.size(), [0.5, 0.5]).scale_from_center(1.0 / zoom);
            painter.add(RectShape::filled(rect, corners, Color32::WHITE.gamma_multiply(light)).with_texture(t.id(), uv));
        }
    }

    /// A port's picture, or its ground where it has none. `light` below 1 is darker. Nothing has to be laid over it for that,
    /// which would be one layer more.
    #[expect(clippy::too_many_arguments)]
    pub fn port(&mut self, painter: &Painter, port: &Port, picture: Option<&Picture>, as_: Use, rect: Rect, corners: impl Into<CornerRadius>, zoom: f32, light: f32) {
        let corners = corners.into();
        let tint = Color32::from_gray((255.0 * light).round() as u8);
        match picture {
            Some(p) => {
                let source = Source::Entry(port.id.clone(), p.file.clone());
                let there = self.get(painter.ctx(), &source, Some(port), rect.size(), as_);
                // Until it is there, the small one from the library, which is soft at this size, or something dark
                // of the port's own. Never both, as each layer of this size takes its time on a slow PC.
                match there.or_else(|| self.kept.get(&(source, Use::Small))?.texture.clone()) {
                    Some(t) => {
                        let uv = cover(t.resolution_vec2(), rect.size(), p.focus).scale_from_center(1.0 / zoom);
                        painter.add(RectShape::filled(rect, corners, tint).with_texture(t.id(), uv));
                    }
                    None => {
                        let [r, g, b] = port.art.ground[1].0;
                        painter.rect_filled(rect, corners, Color32::from_rgb(r, g, b));
                    }
                }
            }
            None => {
                let ground = self.grounds.entry(port.id.clone()).or_insert_with(|| painter.ctx().load_texture(format!("{}/ground", port.id), draw_ground(port), TextureOptions::LINEAR)).clone();
                let uv = cover(ground.resolution_vec2(), rect.size(), [0.5, 0.5]).scale_from_center(1.0 / zoom);
                painter.add(RectShape::filled(rect, corners, tint).with_texture(ground.id(), uv));
            }
        }
    }

    /// A port's picture very small. Only the part around its point, or nothing could be made out.
    pub fn thumb(&mut self, painter: &Painter, port: &Port, rect: Rect, corners: u8) {
        let Some(p) = port.art.picture.as_ref() else { return self.port(painter, port, None, Use::Small, rect, corners, 1.0, 1.0) };
        match self.get(painter.ctx(), &Source::Entry(port.id.clone(), p.file.clone()), Some(port), rect.size() / PART, Use::Small) {
            Some(t) => {
                let uv = small_part(t.resolution_vec2(), rect.size(), p);
                painter.add(RectShape::filled(rect, corners, Color32::WHITE).with_texture(t.id(), uv));
            }
            None => {
                let [r, g, b] = port.art.ground[1].0;
                painter.rect_filled(rect, corners, Color32::from_rgb(r, g, b));
            }
        }
    }

    /// Has a port's picture made ahead.
    pub fn expect(&mut self, ctx: &Context, port: &Port, as_: Use, space: Vec2) {
        if let Some(p) = &port.art.picture {
            _ = self.get(ctx, &Source::Entry(port.id.clone(), p.file.clone()), Some(port), space, as_);
        }
    }

    /// Makes the pages' pictures one after the other, each as it is used and in its size on a page of this
    /// size. It begins once nothing else is on its way and the window has kept its size for a moment.
    pub fn ahead<'a>(&mut self, ctx: &Context, page: Vec2, all: impl Iterator<Item = (&'a Port, Use, Vec2)>) {
        let now = ctx.input(|i| i.time);
        if self.rests.0 != page {
            self.rests = (page, now);
        }
        let left = self.rests.1 + RESTS - now;
        if left > 0.0 {
            return ctx.request_repaint_after(std::time::Duration::from_secs_f64(left));
        }
        let (scale, mut taken) = (ctx.pixels_per_point(), 0);
        for (port, as_, space) in all {
            taken += (space.x * scale) as u64 * (space.y * scale) as u64 * 4;
            if LOADING.load(Ordering::SeqCst) > 0 || taken > AHEAD {
                return;
            }
            self.expect(ctx, port, as_, space);
        }
    }
}

/// Reads a picture and brings it to the size it is shown in.
fn make(job: &Job) -> Result<ColorImage, String> {
    let bytes: Arc<[u8]> = match (&job.key.0, &job.bytes) {
        (_, Some(b)) => b.clone(),
        (Source::File(p), _) => std::fs::read(p).map_err(|e| e.to_string())?.into(),
        (Source::Piece(p), _) => p.read().map_err(|e| e.to_string())?.into(),
        (Source::Entry(port, file), _) => return Err(format!("{port} has no {file}")),
    };
    let mut r = image::ImageReader::new(std::io::Cursor::new(&bytes)).with_guessed_format().map_err(|e| e.to_string())?;
    // The size is checked before it is unpacked, so a bad file can't fill the memory.
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(16384), Some(16384), Some(512 << 20));
    r.limits(limits);
    let mut i = r.decode().map_err(|e| e.to_string())?;
    let (x, y) = (f64::from(job.space[0]) / f64::from(i.width()), f64::from(job.space[1]) / f64::from(i.height()));
    let scale = if job.key.1 == Use::Whole { x.min(y) } else { x.max(y) };
    if scale < 0.98 {
        let to = |v: u32| ((f64::from(v) * scale).round() as u32).max(1);
        let (w, h) = (to(i.width()), to(i.height()));
        // Most of a long way down goes quickly, the rest with care.
        if scale < 0.3 {
            i = i.thumbnail_exact(w * 2, h * 2);
        }
        i = i.resize_exact(w, h, image::imageops::FilterType::CatmullRom);
    }
    let size = [i.width() as usize, i.height() as usize];
    Ok(if i.color().has_alpha() { ColorImage::from_rgba_unmultiplied(size, i.into_rgba8().as_raw()) } else { ColorImage::from_rgb(size, i.into_rgb8().as_raw()) })
}

/// How much of a port's picture is seen where it is very small.
const PART: f32 = 0.6;

/// The part of a picture around the point that says most where it is very small.
fn small_part(picture: Vec2, space: Vec2, p: &Picture) -> Rect {
    let size = cover(picture, space, p.focus).size() * PART;
    let start = |focus: f32, long: f32| (focus - long / 2.0).clamp(0.0, 1.0 - long);
    let [x, y] = p.small.unwrap_or(p.focus);
    Rect::from_min_size(pos2(start(x, size.x), start(y, size.y)), size)
}

/// The file with an icon for shortcuts: on Windows one with every size in it.
fn icon_file(drawn: impl Fn(u32) -> image::RgbaImage) -> Option<Vec<u8>> {
    use image::codecs::ico::{IcoEncoder, IcoFrame};
    let mut out = std::io::Cursor::new(Vec::new());
    if cfg!(windows) {
        let frames: Option<Vec<IcoFrame>> = [16, 24, 32, 48, 64, 256].iter().map(|s| IcoFrame::as_png(&drawn(*s), *s, *s, image::ExtendedColorType::Rgba8).ok()).collect();
        IcoEncoder::new(&mut out).encode_images(&frames?).ok()?;
    } else {
        drawn(256).write_to(&mut out, image::ImageFormat::Png).ok()?;
    }
    Some(out.into_inner())
}

/// The launcher's own icon, so large.
pub fn own_icon(size: u32) -> image::RgbaImage {
    image::RgbaImage::from_raw(size, size, crate::icon::draw(size, crate::icon::CASE)).unwrap_or_default()
}

/// The icon of the launcher's own shortcuts.
pub fn own_shortcut_icon() -> Option<Vec<u8>> {
    icon_file(own_icon)
}

/// The icon of a game's shortcuts, out of the port's picture.
pub fn shortcut_icon(port: &Port) -> Option<Vec<u8>> {
    use image::imageops::FilterType;
    let p = port.art.picture.as_ref()?;
    let whole = image::load_from_memory(port.art_file(&p.file)?).ok()?;
    let part = small_part(vec2(whole.width() as f32, whole.height() as f32), Vec2::splat(1.0), p);
    let of = |v: f32, all: u32| (v * all as f32).round() as u32;
    let piece = whole.crop_imm(of(part.left(), whole.width()), of(part.top(), whole.height()), of(part.width(), whole.width()), of(part.height(), whole.height()));
    icon_file(|size| {
        let mut i = piece.resize_exact(size, size, FilterType::CatmullRom).into_rgba8();
        let (n, round) = (size as f32, size as f32 * 0.18);
        for (x, y, c) in i.enumerate_pixels_mut() {
            // Round corners, soft at their edge.
            let far = |v: u32| (round - (v as f32 + 0.5)).max(v as f32 + 0.5 - (n - round)).max(0.0);
            c[3] = ((round - far(x).hypot(far(y)) + 0.5).clamp(0.0, 1.0) * 255.0) as u8;
        }
        i
    })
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

/// The part of a picture that fills a space without being stretched, as near to a point of it as
/// the picture's edges allow.
pub fn cover(picture: Vec2, space: Vec2, focus: [f32; 2]) -> Rect {
    let (a, b) = (picture.x / picture.y, space.x / space.y);
    let (w, h) = if a > b { (b / a, 1.0) } else { (1.0, a / b) };
    let start = |focus: f32, long: f32| (focus - long / 2.0).clamp(0.0, 1.0 - long);
    Rect::from_min_size(pos2(start(focus[0], w), start(focus[1], h)), vec2(w, h))
}

/// The largest place for a picture inside a space, in its middle, never larger than it is.
pub fn fit(picture: Vec2, space: Rect, scale: f32) -> Rect {
    let k = (space.width() / picture.x).min(space.height() / picture.y).min(1.0 / scale);
    Rect::from_center_size(space.center(), picture * k)
}

/// A colour laid over a place, as strong as `how` says for each point of it (both from 0 to 1, from
/// the top left). Soft enough that no edge shows.
pub fn shade(painter: &Painter, rect: Rect, colour: Color32, how: impl Fn(f32, f32) -> f32) {
    const ACROSS: u32 = 24;
    const DOWN: u32 = 24;
    let mut m = Mesh::default();
    for y in 0..=DOWN {
        for x in 0..=ACROSS {
            let (u, v) = (x as f32 / ACROSS as f32, y as f32 / DOWN as f32);
            m.vertices.push(Vertex { pos: rect.lerp_inside(vec2(u, v)), uv: WHITE_UV, color: colour.gamma_multiply(how(u, v).clamp(0.0, 1.0)) });
        }
    }
    let wide = ACROSS + 1;
    for y in 0..DOWN {
        for x in 0..ACROSS {
            let i = y * wide + x;
            // Where nothing is laid over, nothing is drawn.
            if [i, i + 1, i + wide, i + wide + 1].iter().any(|v| m.vertices[*v as usize].color.a() > 0) {
                m.indices.extend([i, i + 1, i + wide, i + 1, i + wide + 1, i + wide]);
            }
        }
    }
    painter.add(Shape::mesh(m));
}

/// From 0 at `from` to 1 at `to`, starting and ending softly.
pub fn smooth(from: f32, to: f32, at: f32) -> f32 {
    let t = ((at - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_cut_around_its_focus() {
        let near = |a: Rect, b: [f32; 4]| [a.left(), a.top(), a.right(), a.bottom()].iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-4);
        // A wide space shows a strip of a picture, and never beyond its edge.
        assert!(near(cover(vec2(1600.0, 900.0), vec2(1600.0, 450.0), [0.5, 0.5]), [0.0, 0.25, 1.0, 0.75]));
        assert!(near(cover(vec2(1600.0, 900.0), vec2(1600.0, 450.0), [0.5, 0.1]), [0.0, 0.0, 1.0, 0.5]));
        assert!(near(cover(vec2(1600.0, 900.0), vec2(900.0, 900.0), [1.0, 0.5]), [0.4375, 0.0, 1.0, 1.0]));
        let space = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 1000.0));
        assert_eq!(fit(vec2(2000.0, 1000.0), space, 1.0).size(), vec2(1000.0, 500.0));
        assert_eq!(fit(vec2(100.0, 50.0), space, 2.0).size(), vec2(50.0, 25.0));
    }
}
