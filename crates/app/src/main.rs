//! The launcher.

#![cfg_attr(not(feature = "driver"), windows_subsystem = "windows")]

mod app;
mod art;
mod dialogs;
mod icon;
#[cfg(feature = "driver")]
mod driver;
mod icons;
mod say;
mod screens;
mod theme;
mod widgets;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use launcher_core::branding::{ID, NAME};
use launcher_core::catalog;
use launcher_core::net::Net;
use launcher_core::platform::{self, Places};
use launcher_core::settings::Settings;
use launcher_core::shortcuts;

#[derive(Default)]
#[cfg_attr(not(feature = "driver"), allow(dead_code))]
struct Args {
    /// A test run's folder: everything the launcher reads and writes is inside it.
    test: Option<PathBuf>,
    script: Option<PathBuf>,
    out: Option<PathBuf>,
    /// A development build may use the player's real folders only when told so.
    real: bool,
    /// A server on this PC standing in for GitHub, and ports of its own.
    github: Option<String>,
    catalog: Option<PathBuf>,
    /// More arguments for the games a test run starts.
    with: Vec<String>,
    /// The game to play at once, as the shortcuts say.
    play: Option<String>,
    /// Only saves the icon as a picture, for Discord and the like.
    icon: Option<PathBuf>,
}

#[cfg_attr(not(feature = "driver"), allow(unused_mut))]
fn args() -> Result<Args, String> {
    let mut a = Args::default();
    let mut all = std::env::args_os().skip(1);
    while let Some(x) = all.next() {
        let mut path = || all.next().map(PathBuf::from).ok_or_else(|| format!("{} needs a path", x.to_string_lossy()));
        match x.to_str() {
            #[cfg(feature = "driver")]
            Some("--test") => a.test = Some(path()?),
            #[cfg(feature = "driver")]
            Some("--script") => a.script = Some(path()?),
            #[cfg(feature = "driver")]
            Some("--out") => a.out = Some(path()?),
            #[cfg(feature = "driver")]
            Some("--catalog") => a.catalog = Some(path()?),
            #[cfg(feature = "driver")]
            Some("--github") => a.github = Some(path()?.to_string_lossy().into_owned()),
            #[cfg(feature = "driver")]
            Some("--with") => a.with = path()?.to_string_lossy().split('|').map(str::to_owned).collect(),
            Some(shortcuts::PLAY) => a.play = Some(path()?.to_string_lossy().into_owned()),
            #[cfg(feature = "driver")]
            Some("--icon") => a.icon = Some(path()?),
            #[cfg(feature = "driver")]
            Some("--real") => a.real = true,
            _ => {
                return Err(format!("{} is not something the launcher knows", x.to_string_lossy()));
            }
        }
    }
    Ok(a)
}

fn places(a: &Args) -> Result<Places, String> {
    if let Some(root) = &a.test {
        let places = Places::test(ID, &std::path::absolute(root).map_err(|e| e.to_string())?);
        places.prepare_test().map_err(|e| format!("the test folder could not be made: {e}"))?;
        return Ok(places);
    }
    if cfg!(feature = "driver") && !a.real {
        return Err("This is a development build. Start it with --test <folder>, so it can't reach your own games, saves and settings.".into());
    }
    let folder = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from));
    Ok(match folder {
        Some(f) if f.join("portable.txt").is_file() => Places::portable(ID, &f),
        _ => Places::real(ID),
    })
}

fn main() -> ExitCode {
    let given = args();
    if let Ok(Args { icon: Some(file), .. }) = &given {
        const SIZE: u32 = 512;
        let saved = image::save_buffer(file, &icon::draw(SIZE, icon::CASE), SIZE, SIZE, image::ExtendedColorType::Rgba8);
        return if saved.is_ok() { ExitCode::SUCCESS } else { ExitCode::from(2) };
    }
    let (a, places) = match given.and_then(|a| places(&a).map(|p| (a, p))) {
        Ok(x) => x,
        Err(e) => {
            if cfg!(feature = "driver") { eprintln!("{e}") } else { platform::message_box(NAME, &e) }
            return ExitCode::from(2);
        }
    };
    // The launcher may be there already. Then this one only says what it was started for.
    match &a.play {
        Some(id) => shortcuts::leave_wish(&places, id),
        None => _ = shortcuts::take_wish(&places),
    }
    // Two at once would work in the same folders and take each other's files.
    let Some(first) = platform::be_first(&format!("{ID}-{}", places.key())) else { return ExitCode::SUCCESS };
    _ = shortcuts::take_wish(&places);
    launcher_core::log::start(&places);
    let settings = Settings::load(&places);
    let behind = a.script.is_some();
    match run(&a, places, settings, behind, first) {
        Ok(()) => ExitCode::from(result()),
        Err(e) => {
            log::error!("the window could not be opened: {e}");
            if behind { eprintln!("{e}") } else { platform::message_box(NAME, "The window could not be opened. Updating the graphics driver usually helps.") }
            ExitCode::from(3)
        }
    }
}

#[cfg(feature = "driver")]
fn result() -> u8 {
    driver::RESULT.load(std::sync::atomic::Ordering::Relaxed) as u8
}

#[cfg(not(feature = "driver"))]
fn result() -> u8 {
    0
}

fn run(a: &Args, places: Places, settings: Settings, behind: bool, first: platform::First) -> Result<(), String> {
    let size = settings.window.filter(|_| !behind);
    let mut viewport = egui::ViewportBuilder::default()
        .with_title(NAME)
        .with_app_id(ID)
        .with_icon(Arc::new(icon()))
        .with_min_inner_size([760.0, 520.0])
        .with_inner_size(size.map_or([1200.0, 780.0], |s| [s.width.clamp(760.0, 8000.0), s.height.clamp(520.0, 8000.0)]))
        .with_maximized(size.is_some_and(|s| s.maximized));
    if behind {
        // Behind the owner's windows, without the focus, and not in the taskbar.
        viewport = viewport.with_active(false).with_taskbar(false).with_window_level(egui::WindowLevel::AlwaysOnBottom).with_position([40.0, 40.0]);
    }
    let options = eframe::NativeOptions { viewport, centered: !behind && size.is_none(), wgpu_options: graphics(), ..Default::default() };
    #[cfg(feature = "driver")]
    let plan = a.script.as_ref().map(|s| driver::Driver::new(s, a.out.as_deref().unwrap_or(std::path::Path::new(".")), places.test_root.as_deref().unwrap_or(std::path::Path::new(".")))).transpose()?;
    let ports = match &a.catalog {
        Some(folder) => catalog::load_from(folder).map_err(|e| format!("{}: {e}", folder.display()))?,
        None => catalog::load(),
    };
    let net = match &a.github {
        Some(base) => Net::test(base).ok_or("the stand-in for GitHub has to be on this PC")?,
        None => Net::new(),
    };
    let (with, play) = (a.with.clone(), a.play.clone());
    eframe::run_native(
        ID,
        options,
        Box::new(move |cc| {
            if let Some(g) = &cc.wgpu_render_state {
                let i = g.adapter.get_info();
                log::info!("drawing with {} through {:?}", i.name, i.backend);
            }
            // It stays the first for as long as the program runs.
            let (first, ctx) = (Box::leak(Box::new(first)), cc.egui_ctx.clone());
            std::thread::spawn(move || {
                while first.opened_again() {
                    app::AGAIN.store(true, Ordering::Relaxed);
                    ctx.request_repaint();
                }
            });
            #[cfg(feature = "driver")]
            if let Some(d) = plan {
                cc.egui_ctx.enable_accesskit();
                cc.egui_ctx.add_plugin(driver::DriverPlugin(std::sync::Mutex::new(d)));
            }
            Ok(Box::new(app::App::new(cc, places, settings, ports, net, with, play, behind)))
        }),
    )
    .map_err(|e| e.to_string())
}

/// The graphics the window is drawn with. The sparing card first: a launcher has no need of the fast
/// one. Windows' own software drawing is the last resort, and is always there.
fn graphics() -> eframe::egui_wgpu::WgpuConfiguration {
    let mut c = eframe::egui_wgpu::WgpuConfiguration::default();
    if let eframe::egui_wgpu::WgpuSetup::CreateNew(new) = &mut c.wgpu_setup {
        new.power_preference = eframe::wgpu::PowerPreference::LowPower;
        if cfg!(windows) {
            // Every PC with Windows 10 or later has it, down to one without a graphics driver.
            new.instance_descriptor.backends = eframe::wgpu::Backends::DX12;
        }
    }
    c
}

/// On Windows the window takes the program's own icon, which has every size (`Window::use_program_icon`).
fn icon() -> egui::IconData {
    if cfg!(windows) { egui::IconData::default() } else { egui::IconData { rgba: icon::draw(128, icon::CASE), width: 128, height: 128 } }
}

/// Whether a script is at the controls.
pub fn scripted() -> bool {
    static ONCE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ONCE.get_or_init(|| cfg!(feature = "driver") && std::env::args().any(|a| a == "--script"))
}

/// Opens a folder in the system's file manager. In a scripted run it is only written down.
pub fn open_folder(path: &std::path::Path) {
    log::info!("open {}", path.display());
    if !scripted()
        && let Err(e) = platform::open_folder(path)
    {
        log::warn!("it could not be opened: {e}");
    }
}

/// Opens a page in the player's browser. In a scripted run it is only written down.
pub fn open(url: &str) {
    log::info!("open {url}");
    if scripted() {
        return;
    }
    if let Err(e) = platform::open_url(url) {
        log::warn!("it could not be opened: {e}");
    }
}
