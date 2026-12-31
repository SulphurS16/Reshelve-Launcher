//! The graphics card the window is drawn with. Each one is tried in a program of its own before that, which is this
//! same one started with `TRY`. Which card is taken then is in `launcher_core::graphics`.

use std::process::{Command, ExitCode, Stdio};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui_wgpu::{RenderState, WgpuConfiguration, WgpuSetup};
use eframe::wgpu;
use launcher_core::branding::{self, NAME};
use launcher_core::graphics::{self, Memory, Notes, Patience, Trial};
use launcher_core::own_update;
use launcher_core::platform::{self, Card, Places};
use launcher_core::text::tr;

use crate::handover;

/// Has this program only try the card with this number.
pub const TRY: &str = "--try-card";
/// How long that may take in all. The window doesn't wait for it so long.
const LONGEST: Duration = Duration::from_secs(60);
/// When it says for the first time where it is.
const SLOW: Duration = Duration::from_secs(3);

/// The window is there.
pub static DRAWN: AtomicBool = AtomicBool::new(false);
/// Nobody is looking at it.
pub static ASIDE: AtomicBool = AtomicBool::new(false);
/// The launcher does something of its own before the window is there, such as going through the drives. That isn't the
/// card's fault, however long it takes.
pub static AT_WORK: AtomicBool = AtomicBool::new(false);
/// Why it can't be drawn any more.
static LOST: Mutex<Option<String>> = Mutex::new(None);

/// What the window is drawn with.
pub struct Chosen {
    /// None where that is left to the library.
    pub card: Option<Card>,
    pub notes: Notes,
    /// The launcher crashed again and again just now, so it starts with as little as it can.
    pub careful: bool,
}

/// How this launcher is to choose.
pub struct How<'a> {
    /// Without a card, as on a PC that has no driver for one.
    pub software: bool,
    /// How often it came back by itself so far, after something went wrong.
    pub times: u32,
    pub patience: Patience,
    /// Cards of a test run, in front of the real ones, by what is wrong with them. With `only` at the end the real ones
    /// aren't there.
    pub made_up: &'a [String],
}

/// Finds the card to draw with. An error has what is wrong with each.
pub fn choose(places: &Places, how: &How) -> Result<Chosen, Vec<(String, String)>> {
    let (notes, memory) = Notes::open(places, &format!("{} on {} {}", branding::version(), platform::SYSTEM, platform::system_version()));
    let (now, again) = (launcher_core::now(), how.times > 0);
    if how.times >= handover::ENOUGH || again && memory.again_and_again(now) {
        return Err(vec![(String::new(), memory.last())]);
    }
    let careful = memory.careful(now);
    let mut cards = platform::cards();
    log::info!("{} {} with {} graphics cards", platform::SYSTEM, platform::system_version(), cards.iter().filter(|c| !c.software).count());
    for c in &cards {
        log::info!("{}, driver {}, {}", c.name, c.driver, c.id);
    }
    if how.made_up.last().is_some_and(|w| w == "only") {
        cards.truncate(1);
    }
    if let Some(like) = cards.first().cloned() {
        let made_up = |(i, what): (usize, &String)| Card { name: format!("Made Up {what}"), id: format!("0000:{i:04x}/{what}"), driver: "1.0".into(), ..like.clone() };
        cards.splice(0..0, how.made_up.iter().enumerate().map(made_up));
        if how.made_up.last().is_some_and(|w| w == "only") {
            cards.truncate(how.made_up.len() - 1);
        }
    }
    cards.retain(|c| c.software || !how.software);
    if cards.is_empty() {
        return Ok(Chosen { card: None, notes, careful });
    }
    let card = match pick(&notes, &memory, &cards, how) {
        // The tries may be wrong about it, and there is nothing to lose. So the window is begun with the last one, which
        // is Windows' own drawing. If that comes to nothing, the launcher that comes after this one says why.
        Err(why) if !again => {
            log::warn!("not one of the cards passed, {why:?}");
            cards[cards.len() - 1].clone()
        }
        picked => picked?,
    };
    if careful {
        log::warn!("it crashed again and again, so it starts with as little as it can");
    }
    notes.draws(&card);
    Ok(Chosen { card: Some(card), notes, careful })
}

fn pick(notes: &Notes, memory: &Memory, cards: &[Card], how: &How) -> Result<Card, Vec<(String, String)>> {
    let since = Instant::now();
    let card = graphics::choose(notes, memory, cards, how.times > 0, how.patience, try_in_another)?;
    log::debug!("{} was chosen in {} ms", card.name, since.elapsed().as_millis());
    Ok(card)
}

/// What is wrong with a card of a test run.
pub fn made_up(card: &Card) -> Option<&str> {
    card.id.strip_prefix("0000:")?.split_once('/').map(|(_, what)| what)
}

/// Tries a card in another program, and hears from it how that went.
fn try_in_another(card: &Card) -> Trial {
    let mut c = Command::new(own_update::program());
    c.arg(TRY).arg(format!("{} {}", card.luid, made_up(card).unwrap_or_default()));
    platform::unseen(&mut c, true);
    let mut child = match c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn() {
        Ok(c) => c,
        Err(e) => {
            log::warn!("nothing can be tried here: {e}");
            return Trial::Untried;
        }
    };
    // What it says on the way is where it is when it takes long.
    let said = child.stdout.take().map(|out| {
        let name = card.name.clone();
        std::thread::spawn(move || {
            let mut last = String::new();
            for line in std::io::BufRead::lines(std::io::BufReader::new(out)).map_while(Result::ok) {
                match line.split_once(" | ") {
                    Some(("at", place)) => log::warn!("{name} is still at {place}"),
                    Some(("by", place)) => log::warn!("{name} crashed at {place}"),
                    _ => last = line,
                }
            }
            last
        })
    });
    // It ends by itself in time. Should even that not work, it is ended here.
    let since = Instant::now();
    let code = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s.code().unwrap_or(-1) as u32,
            Ok(None) if since.elapsed() < LONGEST + Duration::from_secs(5) => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                _ = child.kill();
                _ = child.wait();
                return Trial::Silent;
            }
        }
    };
    let last = said.and_then(|s| s.join().ok()).unwrap_or_default();
    match last.split_once(" | ").unwrap_or((&last, "")) {
        ("fine", _) => Trial::Fine,
        ("silent", _) => Trial::Silent,
        ("refused", why) => Trial::Refused(why.to_owned()),
        ("crashed", why) => Trial::Crashed(why.to_owned()),
        // It died without being able to say where.
        _ => Trial::Crashed(format!("{code:08x}")),
    }
}

/// All that a program does which was started with `TRY`: it draws one picture with that card, looks whether it came out
/// right, and says so.
pub fn try_card(words: &str) -> ExitCode {
    let (luid, wrong) = words.split_once(' ').unwrap_or((words, ""));
    fn say(line: String) -> ! {
        println!("{}", line.replace(['\r', '\n'], " "));
        // Not even the way out is left to the driver.
        platform::end_now(0)
    }
    platform::when_crashed_say(&["crashed | {what}", "by | {what} < {calls}"]);
    std::panic::set_hook(Box::new(|i| say(format!("refused | {i}"))));
    let trying = platform::this_thread();
    std::thread::spawn(move || {
        std::thread::sleep(SLOW);
        println!("at | {}", platform::where_is(trying));
        std::thread::sleep(LONGEST - SLOW);
        say("silent".into())
    });
    match wrong {
        "crash" => crash(),
        "hang" => std::thread::sleep(LONGEST * 2),
        "refuse" => say("refused | it is made up".into()),
        _ => {}
    }
    match draw_once(luid.parse().unwrap_or(0), wrong == "wrong") {
        Ok(()) => say("fine".into()),
        Err(why) => say(format!("refused | {why}")),
    }
}

/// Does what a broken driver does.
pub fn crash() {
    unsafe { std::ptr::write_volatile(std::ptr::without_provenance_mut::<u32>(8), 1) };
}

/// Draws with the card as the window is drawn, onto a window nobody sees, and reads it back. `wrong`: another
/// picture than it should be, for a test run.
#[cfg(windows)]
fn draw_once(luid: i64, wrong: bool) -> Result<(), String> {
    use eframe::egui_wgpu::capture::CaptureState;
    use eframe::egui_wgpu::{RendererOptions, ScreenDescriptor};
    use egui::{Align2, Color32, ColorImage, FontId, Pos2, RawInput, Rect, TextureOptions, pos2, vec2};
    use wgpu::rwh::{RawDisplayHandle, RawWindowHandle, Win32WindowHandle, WindowsDisplayHandle};

    const SIZE: [u32; 2] = [480, 270];
    const GROUND: Color32 = Color32::from_rgb(24, 32, 40);
    const SHAPE: Color32 = Color32::from_rgb(200, 72, 48);
    const PICTURE: Color32 = Color32::from_rgb(40, 160, 216);
    let text = |e: &dyn std::fmt::Display| e.to_string();

    let window = platform::Unseen::new(SIZE[0] as i32, SIZE[1] as i32).ok_or("there is no window to draw into")?;
    let handle = std::num::NonZeroIsize::new(window.raw()).ok_or("there is no window to draw into")?;
    let config = configuration(Some(luid));
    let instance = pollster::block_on(config.wgpu_setup.new_instance());
    let onto = wgpu::SurfaceTargetUnsafe::RawHandle {
        raw_display_handle: Some(RawDisplayHandle::Windows(WindowsDisplayHandle::new())),
        raw_window_handle: RawWindowHandle::Win32(Win32WindowHandle::new(handle)),
    };
    // The window is there for as long as the surface is.
    let surface = unsafe { instance.create_surface_unsafe(onto) }.map_err(|e| text(&e))?;
    let state = pollster::block_on(RenderState::create(&config, &instance, Some(&surface), RendererOptions::default())).map_err(|e| text(&e))?;
    let (device, queue, format) = (&state.device, &state.queue, state.target_format);
    let usual = surface.get_default_config(&state.adapter, SIZE[0], SIZE[1]).ok_or("it can't draw onto a window")?;
    surface.configure(device, &wgpu::SurfaceConfiguration { format, view_formats: vec![format], present_mode: config.surface.present_mode, ..usual });

    // What a page is made of: a ground, a shape with round corners, a picture and letters.
    let ctx = egui::Context::default();
    crate::theme::install_fonts(&ctx);
    let picture = ctx.load_texture("picture", ColorImage::filled([64, 64], if wrong { SHAPE } else { PICTURE }), TextureOptions::LINEAR);
    let whole = Rect::from_min_size(Pos2::ZERO, vec2(SIZE[0] as f32, SIZE[1] as f32));
    let letters = Rect::from_min_size(pos2(40.0, 190.0), vec2(400.0, 60.0));
    let mut drawn = ctx.run_ui(RawInput { screen_rect: Some(whole), ..Default::default() }, |ui| {
        let p = ui.ctx().layer_painter(egui::LayerId::background());
        p.rect_filled(whole, 0.0, GROUND);
        p.rect_filled(Rect::from_min_size(pos2(40.0, 40.0), vec2(180.0, 120.0)), 16.0, SHAPE);
        p.image(picture.id(), Rect::from_min_size(pos2(260.0, 40.0), vec2(180.0, 120.0)), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        p.text(letters.left_center(), Align2::LEFT_CENTER, NAME, FontId::proportional(36.0), Color32::WHITE);
    });
    let shapes = ctx.tessellate(drawn.shapes, drawn.pixels_per_point);
    let screen = ScreenDescriptor { size_in_pixels: SIZE, pixels_per_point: drawn.pixels_per_point };
    let mut capture = CaptureState::new(device, wgpu::Extent3d { width: SIZE[0], height: SIZE[1], depth_or_array_layers: 1 }, format);
    let (give, seen) = std::sync::mpsc::channel();
    // More than one, as the first ones may only be waiting for each other. The last one is read back.
    const PICTURES: u32 = 3;
    for n in 1..=PICTURES {
        let last = n == PICTURES;
        let mut renderer = state.renderer.write();
        for (id, all) in drawn.textures_delta.set.drain() {
            for one in all {
                renderer.update_texture(device, queue, id, &one);
            }
        }
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let mut work = renderer.update_buffers(device, queue, &mut encoder, &shapes, &screen);
        let frame = match surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => f,
            other => return Err(format!("the window has no room for a picture, {other:?}")),
        };
        let view = if last { &capture.texture } else { &frame.texture }.create_view(&wgpu::TextureViewDescriptor::default());
        let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                depth_slice: None,
            })],
            ..Default::default()
        });
        renderer.render(&mut pass.forget_lifetime(), &shapes, &screen);
        let back = last.then(|| capture.copy_textures(device, Some(&frame), &mut encoder));
        work.push(encoder.finish());
        queue.submit(work);
        if let Some(b) = back {
            let give = give.clone();
            capture.read_screen_rgba(b, vec![egui::ScreenshotCallback::new(move |p| _ = give.send(p))]);
        }
        queue.present(frame);
    }
    device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| text(&e))?;
    let seen = seen.try_recv().map_err(|_| "the picture can't be read back")?;
    let at = |x: usize, y: usize| seen.pixels()[y * SIZE[0] as usize + x];
    let like = |a: Color32, b: Color32| a.to_array().iter().zip(b.to_array()).all(|(x, y)| x.abs_diff(y) <= 6);
    for (what, x, y, colour) in [("ground", 10, 10, GROUND), ("shape", 130, 100, SHAPE), ("picture", 350, 100, PICTURE)] {
        if !like(at(x, y), colour) {
            return Err(format!("it draws something else, the {what} is {:?}", at(x, y)));
        }
    }
    let light = (letters.left() as usize..letters.right() as usize).any(|x| (letters.top() as usize..letters.bottom() as usize).any(|y| like(at(x, y), Color32::WHITE)));
    if light { Ok(()) } else { Err("it draws no letters".into()) }
}

#[cfg(not(windows))]
fn draw_once(_: i64, _: bool) -> Result<(), String> {
    Err("nothing is tried on this system yet".into())
}

/// How the window is drawn, with the card that has this number and none of the others.
pub fn configuration(card: Option<i64>) -> WgpuConfiguration {
    let mut c = WgpuConfiguration::default();
    if let WgpuSetup::CreateNew(new) = &mut c.wgpu_setup {
        // The sparing one where the library picks. A launcher has no need of the fast one.
        new.power_preference = wgpu::PowerPreference::LowPower;
        // A few pictures and letters need no blocks of 256 MB, which would be taken in advance otherwise.
        let usual = new.device_descriptor.clone();
        new.device_descriptor = Arc::new(move |a| wgpu::DeviceDescriptor { memory_hints: wgpu::MemoryHints::MemoryUsage, ..usual(a) });
        #[cfg(windows)]
        {
            // Every PC with Windows 10 or later has it, down to one without a graphics driver. Windows' own compiler
            // goes with it, as any other one would be whatever lies about on that PC.
            new.instance_descriptor.backends = wgpu::Backends::DX12;
            new.instance_descriptor.backend_options.dx12 = wgpu::Dx12BackendOptions { shader_compiler: wgpu::Dx12Compiler::Fxc, ..Default::default() };
            if let Some(luid) = card {
                // The library opens every card to see what it can do. Now it only sees this one, and picks what there is.
                wgpu::hal::dx12::ONLY_ADAPTER.store(luid, std::sync::atomic::Ordering::Relaxed);
                new.native_adapter_selector = Some(Arc::new(|all, _| all.first().cloned().ok_or_else(|| "it isn't there or can't do what is needed".to_owned())));
            }
        }
        #[cfg(not(windows))]
        let _ = card;
    }
    c
}

/// Listens to what happens to the card while the window is there.
pub fn watch(state: &RenderState, ctx: &egui::Context) {
    let i = state.adapter.get_info();
    log::info!("drawing with {} through {:?}", i.name, i.backend);
    let again = ctx.clone();
    let lost = move |why: String| {
        LOST.lock().unwrap().get_or_insert(why);
        again.request_repaint();
    };
    let gone = lost.clone();
    state.device.set_device_lost_callback(move |reason, why| {
        if reason != wgpu::DeviceLostReason::Destroyed {
            gone(why);
        }
    });
    state.device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| lost(e.to_string())));
    #[cfg(feature = "driver")]
    crate::driver::DEVICE.lock().unwrap().replace(state.device.clone());
}

/// Why the window can't be drawn any more, said once.
pub fn lost() -> Option<String> {
    LOST.lock().unwrap().take()
}

/// Says why there is no window, and takes the player to the logs if they like. Behind other windows it is only written
/// down.
pub fn say_why(places: &Places, why: &[(String, String)], behind: bool) {
    let each = |(card, why): &(String, String)| [card.as_str(), why].iter().filter(|w| !w.is_empty()).copied().collect::<Vec<_>>().join("\n");
    let whole = format!("{}\n\n{}", tr("no-window"), why.iter().map(each).collect::<Vec<_>>().join("\n\n"));
    log::error!("there is no window. {}", why.iter().map(|w| each(w).replace('\n', ", ")).collect::<Vec<_>>().join(". "));
    if behind {
        eprintln!("{whole}");
    } else if platform::ask(NAME, &format!("{whole}\n\n{}?", tr("open-logs"))) {
        crate::open_folder(&places.own_cache);
    }
}
