//! The launcher.

#![cfg_attr(not(feature = "driver"), windows_subsystem = "windows")]

mod app;
mod art;
mod covers;
mod dialogs;
mod icon;
#[cfg(feature = "driver")]
mod driver;
mod graphics;
mod handover;
mod icons;
mod letters;
mod say;
mod screens;
mod theme;
mod widgets;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use launcher_core::branding::{self, ID, NAME, UPDATE_KEY};
use launcher_core::catalog::{self, Port};
use launcher_core::graphics::{Notes, Patience};
use launcher_core::net::Net;
use launcher_core::own_update;
use launcher_core::platform::{self, Places};
use launcher_core::settings::Settings;
use launcher_core::shortcuts;
use launcher_core::text;

/// RivaTuner, which many players have for their games' frame rates, draws over every program that uses the graphics
/// card. It looks for this word in a program and leaves it alone where it says 0. The games keep it. (`build.rs`)
#[cfg(windows)]
#[allow(non_upper_case_globals)]
#[used]
#[unsafe(no_mangle)]
pub static RTSSHooksCompatibility: u32 = 0;

#[derive(Default)]
#[cfg_attr(not(feature = "driver"), allow(dead_code))]
struct Args {
    /// A test run's folder: everything the launcher reads and writes is inside it. A release knows it too, so the
    /// very program players get can be tried without reaching anything of theirs.
    test: Option<PathBuf>,
    /// The window stays behind every other one and never takes the keyboard, and the games it starts do the same
    /// and are silent, so a try doesn't get in the way of somebody at the PC. Discord isn't told anything then.
    behind: bool,
    script: Option<PathBuf>,
    out: Option<PathBuf>,
    /// A development build may use the player's real folders only when told so.
    real: bool,
    /// A server on this PC standing in for GitHub, and ports of its own.
    github: Option<String>,
    catalog: Option<PathBuf>,
    /// More arguments for the games a test run starts.
    with: Vec<String>,
    /// The whole screen and everything larger, for a TV.
    big: bool,
    /// Started by the version before this one, which is about to go.
    updated: bool,
    /// Started by one that couldn't go on. True: nobody was looking at it, so this one stays behind.
    anew: Option<bool>,
    /// The public half of the key a test run's own releases are signed with.
    own_key: Option<String>,
    /// The line of a test run's stand-in for Discord.
    discord: Option<String>,
    /// Draws without a graphics card, as on a PC without a driver for one.
    software: bool,
    /// Graphics cards of a test run, by what is wrong with them, and how many seconds they are waited for.
    cards: Vec<String>,
    patience: Option<f32>,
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
            Some("--test") => a.test = Some(path()?),
            Some("--behind") => a.behind = true,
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
            #[cfg(feature = "driver")]
            Some("--own-key") => a.own_key = Some(path()?.to_string_lossy().into_owned()),
            #[cfg(feature = "driver")]
            Some("--discord") => a.discord = Some(path()?.to_string_lossy().into_owned()),
            Some("--software") => a.software = true,
            #[cfg(feature = "driver")]
            Some("--cards") => a.cards = path()?.to_string_lossy().split(',').map(str::to_owned).collect(),
            #[cfg(feature = "driver")]
            Some("--patience") => a.patience = path()?.to_string_lossy().parse().ok(),
            Some(handover::UPDATED) => a.updated = true,
            Some(w) if handover::ANEW.contains(&w) => {
                a.anew = Some(w == handover::ANEW[1]);
                handover::TIMES.store(path()?.to_string_lossy().parse().unwrap_or(handover::ENOUGH), Ordering::Relaxed);
            }
            Some("--big-screen") => a.big = true,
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
    // Where the program is now. After an update another one is there.
    let program = own_update::program();
    platform::take_from_system();
    // Only here to try a graphics card. Nothing else is touched.
    let mut words = std::env::args().skip(1);
    if words.next().as_deref() == Some(graphics::TRY) {
        return graphics::try_card(&words.next().unwrap_or_default());
    }
    if cfg!(feature = "driver")
        && let Ok(v) = std::fs::read_to_string(program.with_file_name("version.txt"))
    {
        branding::pass_for(v.trim().to_owned());
    }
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
    let name = format!("{ID}-{}", places.key());
    let since = std::time::Instant::now();
    let first = loop {
        match platform::be_first(&name) {
            Some(f) => break f,
            // The one before this one needs a moment to go.
            None if (a.updated || a.anew.is_some()) && since.elapsed().as_secs() < 15 => std::thread::sleep(std::time::Duration::from_millis(50)),
            None => return ExitCode::SUCCESS,
        }
    };
    _ = shortcuts::take_wish(&places);
    launcher_core::log::start(&places, a.anew.is_some());
    // A mistake of the launcher's own, wherever it is, is written down.
    std::panic::set_hook(Box::new(|i| log::error!("{}", i.to_string().replace('\n', " "))));
    if let Some(there) = own_update::broken_off() {
        first.leave();
        _ = std::process::Command::new(there).args(std::env::args_os().skip(1)).spawn();
        return ExitCode::SUCCESS;
    }
    let own = own_update::itself(a.own_key.as_deref().unwrap_or(UPDATE_KEY));
    if own.is_some()
        && !a.updated
        && a.anew.is_none()
        && let Some(before) = own_update::went_wrong(&places)
    {
        first.leave();
        _ = std::process::Command::new(before).args(std::env::args_os().skip(1)).spawn();
        return ExitCode::SUCCESS;
    }
    let settings = Settings::load(&places);
    text::choose(settings.language.as_deref());
    let behind = a.behind || a.script.is_some();
    if cfg!(feature = "driver") && program.with_file_name("dies.txt").is_file() {
        return ExitCode::from(9);
    }
    // From here on something of the graphics may go wrong.
    handover::when_crashed(&places, &Notes::at(&places));
    let patience = patience_of(a.patience);
    let how = graphics::How { software: a.software, times: handover::TIMES.load(Ordering::Relaxed), patience, made_up: &a.cards };
    let chosen = match graphics::choose(&places, &how) {
        Ok(c) => c,
        Err(why) => {
            graphics::say_why(&places, &why, behind);
            return ExitCode::from(3);
        }
    };
    give_up_waiting(&places, &chosen.notes, patience.window, behind);
    let (at, notes) = (places.clone(), chosen.notes.clone());
    let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&a, places, settings, own, behind, first, chosen)));
    platform::when_crashed_nothing();
    match ended {
        Ok(Ok(())) => leave(),
        Ok(Err(e)) => {
            log::error!("the window could not be opened: {e}");
            notes.failed(&e);
        }
        Err(why) => {
            let why = why.downcast_ref::<String>().cloned().or_else(|| why.downcast_ref::<&str>().map(|w| (*w).to_owned())).unwrap_or_default();
            notes.broke(&why);
        }
    }
    if !handover::may_come_back() {
        platform::end_now(3);
    }
    // What is under way is stopped in good order, and the time of a game that runs is kept.
    _ = std::panic::catch_unwind(|| app::ENGINE.get().map(launcher_core::engine::Engine::finish));
    // Another one takes over, with another card if that one is no good.
    let aside = behind || graphics::ASIDE.load(Ordering::Relaxed);
    match handover::come_back(&at, aside) {
        Ok(()) => platform::end_now(handover::TAKEN_OVER.into()),
        Err(e) => {
            graphics::say_why(&at, &[(String::new(), e.to_string())], behind);
            ExitCode::from(3)
        }
    }
}

/// How long cards and the window are waited for. A test run may say so itself.
fn patience_of(seconds: Option<f32>) -> Patience {
    seconds.map(Duration::from_secs_f32).map_or_else(Patience::default, |each| Patience { each, all: each * 5, window: each * 5 })
}

/// A driver may still never answer once the window is made with it. Then this launcher ends itself, and another one
/// takes over.
fn give_up_waiting(places: &Places, notes: &Notes, longest: Duration, behind: bool) {
    const LOOK: Duration = Duration::from_millis(200);
    let (places, notes, window) = (places.clone(), notes.clone(), platform::this_thread());
    std::thread::spawn(move || {
        // Counted by its own looks, so that a PC that goes to sleep meanwhile doesn't count.
        let mut waited = Duration::ZERO;
        while waited < longest {
            std::thread::sleep(LOOK);
            if graphics::DRAWN.load(Ordering::Relaxed) {
                return;
            }
            if !graphics::AT_WORK.load(Ordering::Relaxed) {
                waited += LOOK;
            }
        }
        log::error!("the window didn't come up in {} seconds. It is at {}", longest.as_secs(), platform::where_is(window));
        notes.failed("");
        if handover::may_come_back()
            && let Err(e) = handover::come_back(&places, false)
        {
            graphics::say_why(&places, &[(String::new(), e.to_string())], behind);
        }
        platform::end_now(handover::TAKEN_OVER.into());
    });
}

/// Ends the launcher as it should end. What a driver does on the way out harms nobody any more, and isn't waited for.
pub fn leave() -> ! {
    platform::when_crashed_nothing();
    platform::end_now(result().into())
}

#[cfg(feature = "driver")]
fn result() -> u8 {
    driver::RESULT.load(std::sync::atomic::Ordering::Relaxed) as u8
}

#[cfg(not(feature = "driver"))]
fn result() -> u8 {
    0
}

fn run(a: &Args, places: Places, settings: Settings, own: Option<Port>, behind: bool, first: platform::First, chosen: graphics::Chosen) -> Result<(), String> {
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
    let quietly = a.anew == Some(true);
    if quietly {
        viewport = viewport.with_active(false);
    }
    #[cfg(feature = "driver")]
    if chosen.card.as_ref().and_then(graphics::made_up) == Some("fails") {
        return Err("it is made up".into());
    }
    let options = eframe::NativeOptions { viewport, centered: !behind && size.is_none(), wgpu_options: graphics::configuration(chosen.card.as_ref().map(|c| c.luid)), system_font_fallback: false, ..Default::default() };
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
    // Without an app of its own the launcher has nothing to say there, and a test run only talks to its stand-in.
    let discord = match &a.discord {
        Some(line) => Some(("1".to_owned(), line.clone())),
        None => (!behind && !branding::DISCORD_APP.is_empty()).then(|| (branding::DISCORD_APP.to_owned(), "discord-ipc-".to_owned())),
    };
    // Steam says so when it starts something from its own big screen or on a Steam Deck.
    let big = a.big || !behind && ["SteamTenfoot", "SteamDeck"].iter().any(|n| std::env::var(n).is_ok_and(|v| v == "1"));
    eframe::run_native(
        ID,
        options,
        Box::new(move |cc| {
            if let Some(g) = &cc.wgpu_render_state {
                graphics::watch(g, &cc.egui_ctx);
            }
            graphics::AT_WORK.store(true, Ordering::Relaxed);
            // It stays the first for as long as the program runs.
            let (first, ctx): (&'static platform::First, _) = (Box::leak(Box::new(first)), cc.egui_ctx.clone());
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
            #[cfg(feature = "driver")]
            if a.cards.iter().any(|c| c == "slow-drive") {
                std::thread::sleep(patience_of(a.patience).window * 2);
            }
            let app = app::App::new(cc, app::Start { places, settings, ports, own, net, with, wanted: play, discord, big, behind, quietly, chosen, first });
            graphics::AT_WORK.store(false, Ordering::Relaxed);
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| e.to_string())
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

/// Opens the folder a file is in, with the file marked in it. In a scripted run it is only written down.
pub fn show_file(file: &std::path::Path) {
    log::info!("show {}", file.display());
    if scripted() {
        return;
    }
    if let Err(e) = platform::show_file(file, std::env::args().any(|a| a == "--behind")) {
        log::warn!("it could not be shown: {e}");
        open_folder(file.parent().unwrap_or(file));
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
