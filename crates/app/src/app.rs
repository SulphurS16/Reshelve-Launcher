//! The launcher's window: which screen is shown, and what every screen shares.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use egui::{Context, Key, PointerButton, Ui, ViewportCommand};
use launcher_core::archive;
use launcher_core::catalog::Port;
use launcher_core::discord::{self, Discord, Showing};
use launcher_core::engine::{Engine, State, Test};
use launcher_core::graphics::Notes;
use launcher_core::install::Stage;
use launcher_core::net::Net;
use launcher_core::own_update;
use launcher_core::platform::{self, First, Monitor, Places, Window};
use launcher_core::saves::Backup;
use launcher_core::settings::{Settings, WhilePlaying, WindowSize};
use launcher_core::shortcuts;
use launcher_core::text::{self, tr, tr_with};
use launcher_core::trouble::Trouble;
use launcher_pad::{Button, Event, Family, Pads};

use crate::art::Art;
use crate::dialogs::Browser;
use crate::graphics::Chosen;
use crate::screens::game::Tab;
use crate::{graphics, handover, say, screens, theme, widgets};

#[derive(Clone, PartialEq, Debug)]
pub enum Screen {
    /// The first page, beside the library.
    Home,
    /// Every game on a page of its own, there or not.
    All,
    /// The library and the page of the open game.
    Games,
    Settings,
}

/// What works beside the window, for when that comes to an end it didn't want.
pub static ENGINE: OnceLock<Engine> = OnceLock::new();
/// With a window for so long whatever went wrong before is over.
const SETTLED: Duration = Duration::from_secs(300);
/// Set when the player opened the launcher once more. This one shows itself then.
pub static AGAIN: AtomicBool = AtomicBool::new(false);

/// What a port is doing, as the library and its page say it.
#[derive(Clone, PartialEq, Debug)]
pub enum Status {
    Coming,
    NotInstalled,
    Ready,
    Running,
    Working(Stage),
}

/// A question over the page.
#[derive(Clone, Debug)]
pub enum Ask {
    Install { id: String, folder: PathBuf },
    Uninstall { id: String, with_saves: bool },
    Restore { id: String, backup: Backup },
    Reset { id: String },
    /// Everything that is new in a version.
    News { id: String },
    /// Each time the game was played.
    Sessions { id: String },
    /// One of the player's screenshots, as large as the window.
    Look { id: String, at: usize },
    /// Play was pressed before the shaders are made.
    Prepare { id: String, safe: bool },
    /// DLSS was chosen without NVIDIA's file for it.
    Dlss { id: String, row: String, value: String },
    /// A number of the player's own for a setting.
    Number { id: String, row: String },
    /// Another key for a control. The frame it was asked in, whose key press isn't the answer.
    Key { id: String, control: usize, slot: Option<usize>, since: u64 },
    /// An archive of the game, in this folder, or a folder of its archive.
    Pack { id: String, into: PathBuf },
    Unpack { id: String, into: PathBuf },
    /// Everything the launcher put on this PC.
    RemoveEverything { with_saves: bool },
    /// The launcher's own next version, with what is new in it.
    OwnUpdate,
    /// Letters to search with, for a controller.
    Letters,
    /// The archive is made, or the folder, with its size and the other one's.
    PlayFrom { id: String, file: PathBuf, now: u64, before: u64 },
    TrophyKey { id: String },
}

type Sounds = Vec<(String, String)>;

/// A size that takes a while to count.
enum Counted {
    Coming(Receiver<u64>),
    There(u64),
}

/// The PC's monitors and sound devices, looked up beside the window when a page shows them.
#[derive(Default)]
pub struct Devices {
    pub monitors: Vec<Monitor>,
    /// Each by the system's name for it and the name a player knows.
    pub sounds: Sounds,
    coming: Option<Receiver<(Vec<Monitor>, Sounds)>>,
    asked: Option<Instant>,
}

impl Devices {
    pub fn look(&mut self, ctx: &Context) {
        if let Some(found) = self.coming.as_ref().and_then(|c| c.try_recv().ok()) {
            (self.monitors, self.sounds) = found;
            self.coming = None;
        }
        // One may be plugged in meanwhile, so now and then they are looked up again.
        if self.coming.is_none() && self.asked.is_none_or(|a| a.elapsed() > Duration::from_secs(20)) {
            self.asked = Some(Instant::now());
            let (give, coming) = channel();
            self.coming = Some(coming);
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                _ = give.send((platform::monitors(), platform::sound_devices()));
                ctx.request_repaint();
            });
        }
    }
}

pub struct App {
    pub places: Places,
    pub settings: Settings,
    pub engine: Engine,
    /// The engine's state as this frame shows it.
    pub state: Arc<State>,
    pub ask: Option<Ask>,
    pub art: Art,
    pub devices: Devices,
    pub screen: Screen,
    /// The game whose page is open, once the player has taken one.
    pub taken: Option<String>,
    /// That page was opened from the one with all games, and Back leads there.
    pub from_all: bool,
    /// The game among all of them that the keys go on from, such as the one somebody comes back from.
    pub go_on: Option<String>,
    /// What is searched among all games, and whether only those that are there are shown.
    pub find: String,
    pub only_there: bool,
    /// How far the library is closed, from 0 to 1, and whether it lies over the page (narrow windows).
    pub closed: f32,
    pub over: bool,
    /// The part of a game's page that is open, and the page of its settings by its English name.
    pub tab: Tab,
    pub page: String,
    /// Where the page is to be scrolled to next.
    pub scroll_to: Option<f32>,
    /// How far it is scrolled, and how far it has to be for its parts' names to stay at the top.
    pub scrolled: (f32, f32),
    /// Something else was opened in this frame.
    turned: bool,
    /// What the player writes into a dialog's field.
    pub typed: String,
    /// Steam started this one for a game, and shows that game as running until this one goes.
    for_steam: bool,
    /// The size of the game's folder that was asked for last.
    counted: Option<(PathBuf, Counted)>,
    /// The game to be played as soon as it is known to be there, for a start from a shortcut.
    wanted: Option<String>,
    /// The game whose port was asked last what this PC can do.
    looked: Option<String>,
    /// Short words, most of them that something went well, and since when the first one is there.
    notices: VecDeque<(String, bool)>,
    since: f64,
    said: u64,
    /// Whether a game runs that was started here, and whether the window was in front.
    playing: bool,
    in_front: bool,
    /// Where Back goes.
    before: Vec<Screen>,
    /// The control the arrow keys and a controller start from.
    pub first: Option<egui::Id>,
    window: Option<Window>,
    /// A test run's window stays behind every other one.
    behind: bool,
    /// This launcher's place as the only one, which another version takes over after an update.
    place: &'static First,
    /// The other version is starting. Says whether it came up.
    handing: Option<Receiver<bool>>,
    /// The launcher's own next version was asked for by itself already.
    fetched: bool,
    /// The controllers, whether one is in use, and what its buttons are called.
    pads: Pads,
    pub pad: bool,
    pub family: Family,
    /// Its buttons that the open page has to do something about, and how far its stick scrolled.
    pub wishes: Vec<Button>,
    pub pad_scroll: f32,
    /// The open part's name takes the controller, once.
    pub show_tab: bool,
    /// The whole screen and everything larger, for a TV.
    pub big: bool,
    /// The launcher's own window for choosing a folder.
    pub browser: Option<Browser>,
    /// What the player's Discord shows, and what it was told last.
    discord: Option<Discord>,
    told: Option<Showing>,
    /// The window goes after this frame, and the pictures with it.
    rest: bool,
    /// The window has been drawn once.
    seen: bool,
    /// How often it was looked after so far, up to when it is sure to be there.
    turns: u32,
    began: Instant,
    /// What is known of the graphics card, and what is wrong with it in a test run.
    cards: Notes,
    #[cfg_attr(not(feature = "driver"), allow(dead_code))]
    made_up: Option<String>,
    /// It came back while nobody was looking, so it stays behind the other windows at first.
    quietly: bool,
    /// The window was in front once.
    had_front: bool,
    /// It crashed again and again, and leaves the controllers alone for a while.
    careful: bool,
    /// Everything was taken away, and the program's folder is shown for the rest.
    left_all: bool,
}

/// What the launcher starts with.
pub struct Start {
    pub places: Places,
    pub settings: Settings,
    pub ports: Vec<Port>,
    pub own: Option<Port>,
    pub net: Net,
    /// More arguments for the games a test run starts.
    pub with: Vec<String>,
    pub wanted: Option<String>,
    /// The launcher's Discord app, and what Discord's line is called.
    pub discord: Option<(String, String)>,
    /// For a TV from the start, as when Steam's Big Picture opens it.
    pub big: bool,
    pub behind: bool,
    pub quietly: bool,
    pub chosen: Chosen,
    pub first: &'static First,
}

impl App {
    pub fn new(cc: &eframe::CreationContext, start: Start) -> App {
        let Start { places, mut settings, ports, own, net, with, wanted, discord, big, behind, quietly, chosen, first } = start;
        // What the window can do without.
        let discord = discord.filter(|_| !chosen.careful);
        if let Some(v) = own_update::failed(&places) {
            settings.declined = Some(v);
            settings.save(&places);
        }
        theme::install_fonts(&cc.egui_ctx);
        crate::letters::install(&cc.egui_ctx, text::language());
        let window = raw_window(cc);
        if let Some(w) = &window {
            w.use_program_icon();
        }
        let wake = cc.egui_ctx.clone();
        let engine = Engine::start(places.clone(), ports, own, net, settings.library(&places), Test { quiet: behind, args: with }, move || wake.request_repaint());
        let state = engine.state();
        _ = ENGINE.set(engine.clone());
        let mut app = App {
            engine,
            state,
            ask: None,
            art: Art::new(&cc.egui_ctx, chosen.card.as_ref().is_some_and(|c| c.software)),
            devices: Devices::default(),
            screen: Screen::Home,
            taken: None,
            from_all: false,
            go_on: None,
            find: String::new(),
            only_there: false,
            closed: 0.0,
            over: false,
            tab: Tab::Overview,
            page: String::new(),
            scroll_to: None,
            scrolled: (0.0, 0.0),
            turned: false,
            typed: String::new(),
            for_steam: false,
            counted: None,
            wanted: None,
            looked: None,
            notices: VecDeque::new(),
            since: 0.0,
            said: 0,
            playing: false,
            in_front: false,
            before: Vec::new(),
            first: None,
            window,
            behind,
            place: first,
            handing: None,
            fetched: false,
            pads: Pads::start(behind, {
                let ctx = cc.egui_ctx.clone();
                move || ctx.request_repaint()
            }),
            pad: false,
            family: Family::default(),
            wishes: Vec::new(),
            pad_scroll: 0.0,
            show_tab: false,
            big: false,
            browser: None,
            discord: discord.map(|(app, line)| Discord::start(&app, &line)),
            told: None,
            rest: false,
            seen: false,
            turns: 0,
            began: Instant::now(),
            made_up: chosen.card.as_ref().and_then(graphics::made_up).map(str::to_owned),
            cards: chosen.notes,
            quietly,
            had_front: false,
            careful: chosen.careful,
            left_all: false,
            places,
            settings,
        };
        app.apply_look(&cc.egui_ctx);
        app.for_steam = wanted.is_some() && (std::env::var_os("SteamGameId").is_some() || std::env::var_os("SteamAppId").is_some());
        app.want(wanted);
        if big || app.settings.big_screen {
            app.set_big(&cc.egui_ctx, true);
        }
        app
    }

    /// Opens a game's page and plays it, for a start from a shortcut.
    fn want(&mut self, id: Option<String>) {
        if let Some(id) = id.filter(|id| self.engine.port(id).is_some()) {
            log::info!("started for {id}");
            self.screen = Screen::Games;
            self.taken = Some(id.clone());
            self.wanted = Some(id);
        }
    }

    /// The launcher's own next version: fetched by itself if the player wants that, and started once it is in
    /// place.
    fn next_version(&mut self, ctx: &Context) {
        let next = &self.state.next;
        if self.settings.update_automatically
            && !self.fetched
            && let Some(r) = &next.newer
            && self.settings.declined.as_deref() != Some(r.version.to_string().as_str())
        {
            self.fetched = true;
            self.engine.update_own(false);
        }
        if next.placed && self.handing.is_none() {
            log::info!("another version is in place and starts");
            self.save_settings();
            let (give, coming) = channel();
            let (engine, places, place, ctx) = (self.engine.clone(), self.places.clone(), self.place, ctx.clone());
            std::thread::spawn(move || {
                engine.finish();
                _ = give.send(handover::start_other(&places, place));
                ctx.request_repaint();
            });
            self.handing = Some(coming);
        }
        match self.handing.as_ref().and_then(|h| h.try_recv().ok()) {
            Some(true) => ctx.send_viewport_cmd(ViewportCommand::Close),
            Some(false) => {
                self.settings.declined = self.state.next.newer.as_ref().map(|r| r.version.to_string());
                self.save_settings();
                self.engine.own_failed();
                own_update::up(&self.places);
                self.handing = None;
            }
            None => {}
        }
    }

    /// Notes that the window is there, and stops when it can't be drawn any more, as after a new graphics driver was
    /// put in. Another launcher takes over then (`main.rs`).
    fn look_after_the_window(&mut self, ctx: &Context) {
        // Before it was in front for the first time the player still waits for it.
        self.had_front |= self.in_front;
        let aside = self.behind || !self.in_front && (self.had_front || self.quietly);
        graphics::ASIDE.store(aside, Ordering::Relaxed);
        platform::when_crashed_quietly(aside);
        // This comes before every picture, so by the third time two of them came through.
        if self.turns < 3 {
            self.turns += 1;
            log::debug!("turn {}", self.turns);
            if self.turns < 3 {
                ctx.request_repaint();
            } else {
                graphics::DRAWN.store(true, Ordering::Relaxed);
                self.cards.drawn();
                own_update::up(&self.places);
                handover::when_crashed(&self.places, &self.cards);
            }
        }
        if self.began.elapsed() > SETTLED && (self.careful || handover::TIMES.load(Ordering::Relaxed) > 0) {
            self.careful = false;
            handover::TIMES.store(0, Ordering::Relaxed);
            handover::when_crashed(&self.places, &self.cards);
        }
        if let Some(why) = graphics::lost() {
            panic!("the graphics card is gone. {why}");
        }
    }

    /// Whether the launcher has an app of its own at Discord.
    pub fn has_discord(&self) -> bool {
        self.discord.is_some()
    }

    /// Has Discord show the game that was started here, or the launcher while it is open.
    fn tell_discord(&mut self, ctx: &Context) {
        let Some(d) = &self.discord else { return };
        let game = self.state.running.iter().find_map(|(id, began)| Some((self.engine.port(id)?, (*began)?)));
        let open = !ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        let now = match game {
            _ if !self.settings.discord_status => None,
            Some((p, began)) => {
                let version = self.state.installed(&p.id).map(|i| i.version.to_string()).unwrap_or_default();
                Some(Showing { game: Some(p.game.clone()), more: format!("{} {version}", p.port), picture: p.id.clone(), since: Some(began) })
            }
            None => open.then(|| Showing { game: None, more: tr("library"), picture: discord::ICON.into(), since: None }),
        };
        if now != self.told {
            d.show(now.clone());
            self.told = now;
        }
    }

    /// Plays the wanted game once its page knows enough of it.
    fn play_wanted(&mut self) {
        let Some(id) = &self.wanted else { return };
        if self.state.running.contains_key(id) {
            self.wanted = None;
        } else if self.state.known.get(id).is_some_and(|k| k.at.is_some()) {
            self.engine.play(id, false);
            self.wanted = None;
        }
    }

    pub fn apply_look(&mut self, ctx: &egui::Context) {
        theme::apply(ctx, self.settings.look);
        if let Some(w) = &self.window {
            w.colour_title_bar(theme::rgb(theme::p().ground), theme::rgb(theme::p().text));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(if theme::p().dark { egui::SystemTheme::Dark } else { egui::SystemTheme::Light }));
    }

    /// Has the whole screen and everything larger, or a window again.
    pub fn set_big(&mut self, ctx: &Context, on: bool) {
        self.big = on;
        if !on {
            ctx.set_zoom_factor(1.0);
        }
        if !self.behind {
            ctx.send_viewport_cmd(ViewportCommand::Fullscreen(on));
        }
    }

    /// On a big screen a page is as high as in a usual window, however many points the screen has.
    fn zoom(&self, ctx: &Context) {
        const HIGH: f32 = 720.0;
        let now = ctx.zoom_factor();
        let wanted = (ctx.content_rect().height() * now / HIGH).clamp(1.0, 4.0);
        if self.big && (wanted - now).abs() > 0.01 {
            ctx.set_zoom_factor(wanted);
        }
    }

    /// What the controller's buttons are as keys, for everything that can be done by keyboard. The others wait
    /// for the page that is open.
    fn by_pad(&mut self) -> Vec<egui::Event> {
        let mut out = Vec::new();
        for e in self.pads.events().collect::<Vec<_>>() {
            let b = match e {
                Event::Family(f) => {
                    self.family = f;
                    continue;
                }
                Event::Scroll(by) => {
                    self.pad_scroll += by;
                    continue;
                }
                Event::Pressed(b) => b,
            };
            self.pad = true;
            let key = match b {
                Button::Up => Key::ArrowUp,
                Button::Down => Key::ArrowDown,
                Button::Left => Key::ArrowLeft,
                Button::Right => Key::ArrowRight,
                Button::South => Key::Enter,
                Button::East => Key::Escape,
                _ => {
                    self.wishes.push(b);
                    continue;
                }
            };
            // A key for the game is waited for, and these aren't meant.
            if matches!(self.ask, Some(Ask::Key { .. })) && b != Button::East {
                continue;
            }
            for pressed in [true, false] {
                out.push(egui::Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: egui::Modifiers::NONE });
            }
        }
        out
    }

    /// Says a few words at the bottom of the window, which go by themselves. `well`: something went well.
    pub fn say(&mut self, ctx: &Context, text: String, well: bool) {
        if self.notices.is_empty() {
            self.since = ctx.input(|i| i.time);
        }
        self.notices.push_back((text, well));
    }

    pub fn save_settings(&self) {
        self.settings.save(&self.places);
    }

    pub fn status(&self, port: &Port) -> Status {
        if let Some(j) = self.state.jobs.get(&port.id) {
            Status::Working(j.stage)
        } else if self.state.running.contains_key(&port.id) {
            Status::Running
        } else if self.state.installed(&port.id).is_some() {
            Status::Ready
        } else if port.here().is_some() && !self.state.unreleased.contains(&port.id) {
            Status::NotInstalled
        } else {
            Status::Coming
        }
    }

    /// Asks where a port should go, with the usual place filled in.
    pub fn ask_install(&mut self, port: &Port) {
        // Where it was, if only its program is gone.
        let folder = match self.state.troubles.get(&port.id) {
            Some(Trouble::ProgramGone(_, folder)) => folder.clone(),
            _ => self.engine.folder_in(port, &self.settings.library(&self.places)),
        };
        self.ask = Some(Ask::Install { id: port.id.clone(), folder });
    }

    pub fn go(&mut self, to: Screen) {
        if to == Screen::Settings {
            // The languages are listed there by their own names.
            crate::letters::prepare();
            self.engine.look_at_itself();
        }
        log::debug!("to {to:?}");
        self.before.push(std::mem::replace(&mut self.screen, to));
        (self.first, self.turned) = (None, true);
    }

    pub fn back(&mut self) {
        if let Some(s) = self.before.pop() {
            log::debug!("back to {s:?}");
            self.screen = s;
            (self.first, self.turned) = (None, true);
        }
    }

    /// The game whose page is open, or was: the one the player took, or the one the first page shows.
    pub fn open(&self) -> String {
        self.taken.clone().unwrap_or_else(|| self.latest())
    }

    /// The game the first page shows large: the one played last of those that are there, else the first that
    /// is there or can be got.
    pub fn latest(&self) -> String {
        let ports = self.engine.ports();
        let there = |p: &&Port| self.state.installed(&p.id).is_some();
        let last = ports.iter().filter(there).filter_map(|p| Some((self.state.times.last(&p.id)?, p))).max_by_key(|(at, _)| *at).map(|(_, p)| p);
        let first = last.or_else(|| ports.iter().find(there)).or_else(|| ports.iter().find(|p| self.status(p) != Status::Coming));
        first.unwrap_or(&ports[0]).id.clone()
    }

    /// Opens the first page.
    pub fn go_home(&mut self) {
        log::debug!("to the first page");
        self.screen = Screen::Home;
        (self.scroll_to, self.turned) = (Some(0.0), true);
    }

    /// Opens the page with all games. Back from one that was opened there it is as it was left.
    pub fn go_all(&mut self) {
        log::debug!("to all games");
        let back = self.screen == Screen::Games && self.from_all;
        if !back {
            self.find.clear();
            (self.only_there, self.from_all, self.scroll_to) = (false, false, Some(0.0));
        }
        (self.screen, self.go_on, self.turned) = (Screen::All, self.taken.clone().filter(|_| back), true);
    }

    /// Opens a game's page.
    pub fn choose(&mut self, id: &str) {
        log::debug!("to {id}");
        self.from_all = false;
        self.taken = Some(id.to_owned());
        self.screen = Screen::Games;
        (self.tab, self.scroll_to, self.turned) = (Tab::Overview, Some(0.0), true);
        self.page.clear();
        self.engine.look_into(id);
    }

    /// How many bytes a game's folder has, or would have out of its archive, once they are counted beside the window.
    pub fn game_size(&mut self, folder: &std::path::Path) -> Option<u64> {
        if self.counted.as_ref().is_none_or(|(f, _)| f != folder) {
            let (give, coming) = channel();
            let of = folder.to_path_buf();
            std::thread::spawn(move || {
                let packed = || archive::Archive::open(&of).and_then(|a| a.whole()).unwrap_or_default();
                _ = give.send(if archive::is_one(&of) { packed() } else { launcher_core::files::size_of(&of) });
            });
            self.counted = Some((folder.to_path_buf(), Counted::Coming(coming)));
        }
        let (_, c) = self.counted.as_mut()?;
        if let Counted::Coming(coming) = c
            && let Ok(n) = coming.try_recv()
        {
            *c = Counted::There(n);
        }
        if let Counted::There(n) = c { Some(*n) } else { None }
    }

    /// Has the port look what this PC can do, once for each game that is opened.
    pub fn look_at_pc(&mut self, id: &str) {
        if self.looked.as_deref() != Some(id) {
            self.looked = Some(id.to_owned());
            self.engine.look_at_pc(id);
        }
    }

    /// Opens or closes the library, and leaves it so for the next time.
    pub fn keep_library(&mut self, open: bool) {
        log::debug!("the library is {}", if open { "open" } else { "closed" });
        self.settings.library_open = open;
        // What the keys come to first is on the page then.
        self.first = None;
        self.save_settings();
    }

    pub fn open_tab(&mut self, tab: Tab) {
        log::debug!("part {tab:?}");
        self.tab = tab;
        self.new_part();
    }

    /// What is under the parts' names is something else now.
    pub fn new_part(&mut self) {
        self.turned = true;
        // A part begins at its top, with the parts' names where they are now.
        let (now, stays) = self.scrolled;
        if now > stays {
            self.scroll_to = Some(stays + 1.0);
        }
    }

    /// What has happened beside the window since the last frame.
    fn news(&mut self, ctx: &Context) {
        for (n, done) in &self.state.clone().done {
            if *n > self.said {
                self.said = *n;
                self.say(ctx, say::done(done), true);
            }
        }
        if let Some((id, safe)) = self.state.ask_first.clone() {
            self.engine.answered();
            self.ask = Some(Ask::Prepare { id, safe });
        }
        if let Some((id, file, now, before)) = self.state.packed.clone() {
            self.engine.packed_answered();
            self.ask = Some(Ask::PlayFrom { id, file, now, before });
        }
        let front = ctx.input(|i| i.focused);
        if front && !self.in_front {
            // The player may have been in the game, or changed something elsewhere.
            self.engine.find_running();
            self.engine.look_into(&self.open());
        }
        self.in_front = front;
        let playing = self.state.running.values().any(Option::is_some);
        if playing != self.playing {
            self.playing = playing;
            if !playing && self.for_steam && self.state.troubles.is_empty() {
                log::info!("the game Steam started is over, and so is this");
                return ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            // What went wrong, and what can be done about it, is on the game's own page.
            let ended = self.state.troubles.iter().find(|(_, t)| matches!(t, Trouble::Ended(_))).map(|(id, _)| id.clone());
            if let Some(id) = ended.filter(|_| !playing && matches!(self.screen, Screen::Home | Screen::All)) {
                self.choose(&id);
            }
            self.out_of_the_way(ctx, playing);
            // The memory is the game's while the window isn't there.
            self.rest = playing && self.settings.while_playing != WhilePlaying::StayOpen;
        }
    }

    /// Makes room for a game that was started here, and comes back when it is over.
    fn out_of_the_way(&self, ctx: &Context, playing: bool) {
        let how = self.settings.while_playing;
        log::info!("{} while a game runs: {how:?}", if playing { "what the launcher does" } else { "back from what it did" });
        if how == WhilePlaying::StayOpen {
            return;
        }
        match (how, playing) {
            (WhilePlaying::Hide, true) => ctx.send_viewport_cmd(ViewportCommand::Visible(false)),
            _ if self.behind && playing => {
                if let Some(w) = self.window.as_ref() {
                    w.show_quietly(false);
                }
            }
            (_, true) => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
            (_, false) => self.come_to_the_front(ctx),
        }
    }

    fn come_to_the_front(&self, ctx: &Context) {
        if self.behind {
            // Only back, without ever coming in front of the owner's windows.
            if let Some(w) = self.window.as_ref() {
                w.show_quietly(true);
            }
            return;
        }
        ctx.send_viewport_cmd(ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
    }

    /// Back by Escape, Backspace or the mouse's back button, and which of mouse and keys is in use.
    fn keys(&mut self, ctx: &egui::Context) {
        let (moves, mouse, back) = ctx.input(|i| {
            let moves = [Key::Tab, Key::ArrowUp, Key::ArrowDown, Key::ArrowLeft, Key::ArrowRight].iter().any(|k| i.key_pressed(*k));
            let mouse = i.pointer.delta().length_sq() > 0.5 || i.pointer.any_pressed();
            (moves, mouse, i.key_pressed(Key::Escape) || i.pointer.button_pressed(PointerButton::Extra1))
        });
        if moves {
            widgets::set_keys_in_use(ctx, true);
            if ctx.memory(|m| m.focused().is_none()) {
                // The first press only shows where the player is. The next one moves on from there.
                self.mark(ctx);
            }
        } else if mouse {
            widgets::set_keys_in_use(ctx, false);
            self.pad = false;
        }
        if back && self.ask.is_none() && self.browser.is_none() && !self.over && !egui::Popup::is_any_open(ctx) {
            // From a game and the first page the way back is to the library, which may be closed. What was come to by
            // the page with all games goes back there.
            if self.screen == Screen::Settings {
                self.back();
            } else if self.screen == Screen::All && !self.find.is_empty() {
                self.find.clear();
            } else if self.screen == Screen::Games && self.from_all {
                self.go_all();
            } else if self.closed > 0.0 {
                screens::library::open(self, ctx);
            } else if widgets::keys_in_use(ctx) {
                self.mark(ctx);
            }
        }
    }

    /// Marks where the player is: the open game in the library, or the first thing of another page. Where that isn't
    /// there, or something lies over it, it is whatever comes first.
    fn mark(&self, ctx: &Context) {
        let free = self.ask.is_none() && self.browser.is_none();
        let first = self.first.filter(|id| free && ctx.read_response(*id).is_some());
        ctx.memory_mut(|m| match first {
            Some(id) => {
                m.request_focus(id);
                m.move_focus(egui::FocusDirection::None);
            }
            None => m.move_focus(egui::FocusDirection::Next),
        });
    }

    fn remember_window(&mut self, ctx: &egui::Context) {
        if self.behind {
            return;
        }
        let now = ctx.input(|i| {
            let v = i.viewport();
            v.inner_rect.filter(|_| v.minimized != Some(true)).map(|r| WindowSize { width: r.width(), height: r.height(), maximized: v.maximized.unwrap_or(false) })
        });
        if let Some(mut now) = now {
            // The size to come back to is the one before it was maximized.
            if let (true, Some(old)) = (now.maximized, self.settings.window) {
                (now.width, now.height) = (old.width, old.height);
            }
            self.settings.window = Some(now);
        }
    }
}

#[cfg(windows)]
fn raw_window(cc: &eframe::CreationContext) -> Option<Window> {
    use eframe::wgpu::rwh::{HasWindowHandle as _, RawWindowHandle};
    match cc.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(Window::from_raw(h.hwnd.get())),
        _ => None,
    }
}

#[cfg(not(windows))]
fn raw_window(_: &eframe::CreationContext) -> Option<Window> {
    None
}

impl eframe::App for App {
    /// Before every frame, and also while the window is minimized or hidden and nothing is drawn. That
    /// is how it comes back when a game ends.
    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.state = self.engine.state();
        self.look_after_the_window(ctx);
        self.news(ctx);
        if AGAIN.swap(false, Ordering::Relaxed) {
            log::info!("opened again");
            self.want(shortcuts::take_wish(&self.places));
            self.come_to_the_front(ctx);
        }
        self.play_wanted();
        self.next_version(ctx);
        self.tell_discord(ctx);
        // A controller belongs to the game while one runs, and to other programs while they are in front.
        self.pads.set_awake((self.in_front || self.behind) && self.state.running.is_empty() && !self.careful);
        if self.state.gone && !std::mem::replace(&mut self.left_all, true) {
            // What is left is the program itself, which can't take itself away.
            if let Some(f) = own_update::program().parent() {
                crate::open_folder(f);
            }
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn raw_input_hook(&mut self, _: &Context, raw: &mut egui::RawInput) {
        let events = self.by_pad();
        #[cfg(feature = "driver")]
        crate::driver::BY_PAD.lock().unwrap().extend(events.iter().cloned());
        raw.events.extend(events);
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.zoom(&ctx);
        if self.behind && let Some(w) = &self.window {
            w.send_to_back();
        }
        if !std::mem::replace(&mut self.seen, true) {
            if let Some(w) = self.window.as_ref().filter(|_| self.quietly) {
                w.send_to_back();
            }
            #[cfg(feature = "driver")]
            match self.made_up.as_deref() {
                Some("dies" | "crash") => graphics::crash(),
                Some("stops") => std::thread::sleep(Duration::from_secs(600)),
                _ => {}
            }
        }
        self.art.take_in(&ctx);
        self.keys(&ctx);
        self.remember_window(&ctx);
        #[cfg(feature = "driver")]
        for b in crate::driver::PRESSES.lock().unwrap().drain(..) {
            self.pads.press(b);
        }
        #[cfg(feature = "driver")]
        if crate::driver::CLOSE_GAME.swap(false, std::sync::atomic::Ordering::Relaxed) {
            self.engine.ask_to_close();
        }
        // The window is wiped with the ground already (`clear_color`).
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let whole = ui.max_rect();
            let bar = if self.pad { screens::hints::HIGH } else { 0.0 };
            if self.ask.is_some() || self.browser.is_some() || self.screen == Screen::Settings {
                // What only a game's page does isn't kept for it.
                self.wishes.clear();
            }
            let page = whole.with_max_y(whole.bottom() - bar);
            ui.scope_builder(egui::UiBuilder::new().max_rect(page), |ui| {
                ui.set_clip_rect(page);
                match self.screen.clone() {
                    Screen::Home | Screen::All | Screen::Games => screens::library::show(self, ui),
                    Screen::Settings => screens::settings::show(self, ui),
                }
            });
            if bar > 0.0 {
                screens::hints::show(self, ui, whole.with_min_y(page.bottom()));
            }
        });
        screens::ask::show(self, &ctx);
        screens::browse::show(self, &ctx);
        if std::mem::take(&mut self.turned) {
            // This frame is thrown away and drawn anew at once, so the first one the player sees has the new page
            // whole, at its top and with nothing left of the old one.
            ctx.request_discard("another page");
            ctx.request_repaint();
        }
        if std::mem::take(&mut self.rest) {
            self.art.forget();
            std::thread::spawn(|| {
                // Once the window is gone.
                std::thread::sleep(std::time::Duration::from_secs(3));
                launcher_core::platform::give_memory_back();
            });
        }
        if let Some((text, well)) = self.notices.front()
            && !widgets::notice(&ctx, text, *well, self.since)
        {
            self.notices.pop_front();
            self.since = ctx.input(|i| i.time);
        }
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        theme::p().ground.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self) {
        // What another version took over isn't this one's to change any more, and neither is what was taken away.
        if self.handing.is_some() {
            log::info!("closed for the next version");
        } else if !self.state.gone {
            if !self.behind {
                self.save_settings();
            }
            self.engine.finish();
            self.engine.place_own();
            self.cards.closed();
            log::info!("closed");
        }
        crate::leave();
    }
}

/// How a state is said.
pub fn status_words(s: &Status) -> String {
    let percent = |name: &str, part: f64| tr_with(name, &[("percent", &format!("{}", (part * 100.0).floor()))]);
    let of = |n: u64, all: u64| n as f64 / all.max(1) as f64;
    tr(match s {
        Status::Coming => "coming",
        Status::NotInstalled => "not-installed",
        Status::Ready => "ready",
        Status::Running => "running",
        Status::Working(Stage::Downloading(n, all)) => return percent("downloading", of(*n, *all)),
        Status::Working(Stage::FetchingDlss(n, all)) => return percent("fetching-dlss", of(*n, *all)),
        Status::Working(Stage::Preparing(f)) => return percent("preparing", f64::from(*f)),
        Status::Working(Stage::Moving(f)) => return percent("moving", f64::from(*f)),
        Status::Working(Stage::Packing(f)) => return percent("packing", f64::from(*f)),
        Status::Working(Stage::Spreading(f)) => return percent("unpacking-game", f64::from(*f)),
        Status::Working(Stage::CheckingGame) => "checking-game",
        Status::Working(Stage::Starting) => "starting",
        Status::Working(Stage::Checking) => "checking",
        Status::Working(Stage::Unpacking) => "unpacking",
        Status::Working(Stage::Waiting) => "waiting",
        Status::Working(Stage::Removing) => "removing",
    })
}

/// How far a stage is, from 0 to 1, where that can be said.
pub fn part(stage: &Stage) -> Option<f32> {
    match stage {
        Stage::Downloading(done, all) | Stage::FetchingDlss(done, all) => Some((*done as f64 / (*all).max(1) as f64) as f32),
        Stage::Preparing(f) | Stage::Moving(f) | Stage::Packing(f) | Stage::Spreading(f) => Some(*f),
        _ => None,
    }
}
