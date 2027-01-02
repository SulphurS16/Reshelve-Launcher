//! The launcher at work: what is installed, what GitHub has, and the jobs going on. The window only
//! looks at its state and asks it for things. Everything slow runs beside the window.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use launcher_platform::Places;

use crate::achievements::{self, Achievements};
use crate::asks::{Made, Program};
use crate::catalog::{FileList, Need, Port};
use crate::files::{beside, read_own, size_of, write_own};
use crate::game_files::{self, Files, Own};
use crate::github::{self, Memory, Remote};
use crate::install::{self, Job, Stage, Where};
use crate::keys::{self, Bound, Hand};
use crate::library::{Installed, Library, Origin};
use crate::net::Net;
use crate::pc_settings::{self, Pc, Values};
use crate::saves::{self, Backup, Taken, Why};
use crate::shots::{self, Shot};
use crate::star::Star;
use crate::swap::{Set, Swap};
use crate::times::Times;
use crate::trouble::{Trouble, disk};
use crate::version::Version;
use crate::{archive, branding, dlss, download, ended, find, moving, notes, own_update, package, shortcuts, steam, text, trophies, whole};

/// How long Play waits for the word whether the shaders are made.
const PATIENCE: Duration = Duration::from_secs(6);

/// GitHub is asked at most once an hour, and while the launcher stays open every four.
const FRESH: i64 = 3600;
const AGAIN: Duration = Duration::from_secs(4 * 3600);
/// About a port that isn't out yet it is asked sooner, as people wait for that one.
const COMING: i64 = 600;

/// A job as the window shows it.
#[derive(Clone, Debug)]
pub struct Working {
    pub stage: Stage,
    /// Bytes a second, once it is known.
    pub speed: f32,
    cancel: Arc<AtomicBool>,
}

/// What the launcher knows of an installed game's own things, read from its files.
#[derive(Clone, Debug, Default)]
pub struct Known {
    pub at: Option<Where>,
    /// The player's own copy of the game, and what the port says of it besides that it can be used.
    pub own: Own,
    pub said: Vec<String>,
    pub settings: Values,
    pub keys: Bound,
    /// What this PC can do, as far as the port has looked.
    pub pc: Arc<Pc>,
    /// NVIDIA's files for DLSS are there.
    pub dlss: bool,
    /// They are, and it couldn't start the last time.
    pub dlss_failed: bool,
    /// Of the files some settings need, those that are there.
    pub files: BTreeSet<String>,
    /// The choices the player's copy of the game doesn't have, such as languages, by row.
    pub missing: BTreeMap<String, Vec<String>>,
    /// The player has given their trophy key.
    pub key: bool,
    /// The game's folder the player chose, whose update is missing there.
    pub apart: Option<PathBuf>,
    /// The version the player can go back to.
    pub before: Option<Version>,
    /// Whether it is in Steam's list. None without Steam.
    pub steam: Option<bool>,
    /// Whether there are shortcuts on the desktop and in the system's menu.
    pub shortcuts: [bool; 2],
    pub achievements: Option<Achievements>,
    /// Whether there are saves.
    pub saves: bool,
    pub backups: Vec<Backup>,
    pub shots: Vec<Shot>,
}

/// Whether a game's shaders are made for the player's graphics card.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shaders {
    /// Nobody has asked yet, or the port has nothing to prepare.
    #[default]
    Unknown,
    Asking,
    Missing,
    Ready,
    /// All that can be made. The game makes the rest while it runs.
    Nearly,
}

/// Something that went well and is worth a word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Done {
    BackedUp,
    Restored,
    SettingsReset,
    KeysReset,
    /// The port takes the saves in when it starts next.
    ImportWaits,
    Imported(usize),
    SavesMoved,
    /// The player's copy of the game is right, in this version, or whole down to the last byte.
    GameFound(String),
    GameWhole,
    /// All of its files are there. What is in them isn't looked at.
    GameThere,
    ShadersReady,
    DlssReady,
    /// Settings were chosen for this graphics card.
    Suited(String),
    KeyKept,
    CacheMoved,
    InSteam,
    /// A port is in this version now.
    Updated(Version),
}

/// Where the launcher itself can be started from besides its folder.
#[derive(Clone, Debug, Default)]
pub struct Itself {
    /// The desktop and the system's menu.
    pub shortcuts: [bool; 2],
    /// Steam's list. None without Steam.
    pub steam: Option<bool>,
    /// What kept the last change from being made, and of which shortcut. None there stands for Steam.
    pub trouble: Option<(Option<shortcuts::On>, Trouble)>,
}

/// The launcher's own next version.
#[derive(Clone, Debug, Default)]
pub struct Next {
    /// A newer release than this one, which can be put in its place.
    pub newer: Option<Remote>,
    pub working: Option<Working>,
    pub trouble: Option<Trouble>,
    /// Its files are ready and go in place when the launcher is closed.
    pub ready: bool,
    /// Another version is in place, and is to be started.
    pub placed: bool,
    /// The version the player can go back to.
    pub before: Option<Version>,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub next: Next,
    pub itself: Itself,
    pub library: Library,
    /// The latest release of each port that has one the launcher can use.
    pub remotes: BTreeMap<String, Remote>,
    pub jobs: BTreeMap<String, Working>,
    /// What went wrong last, until it is tried again or sent away.
    pub troubles: BTreeMap<String, Trouble>,
    pub sizes: BTreeMap<String, u64>,
    /// The copies of games that were gone through since the start (`whole::mark`).
    gone_through: BTreeSet<String>,
    /// Downloads that were stopped on the way, and how much is there.
    pub parts: BTreeMap<String, u64>,
    /// Everything the launcher put on this PC is gone, and it has nothing left to do.
    pub gone: bool,
    /// Looking for ports the player has already.
    pub looking: bool,
    /// Games running now, and since when. A game the player started elsewhere has no time.
    pub running: BTreeMap<String, Option<i64>>,
    pub shaders: BTreeMap<String, Shaders>,
    /// Play was pressed for these before it was known whether their shaders are made.
    pub pressed: BTreeMap<String, bool>,
    /// The first settings are picked for these, and the game starts right after that.
    pub starting: BTreeSet<String>,
    /// The launcher asks whether to prepare the shaders first, for one start in safe mode or not.
    pub ask_first: Option<(String, bool)>,
    /// A copy of the game is one file now, or a folder again. The launcher asks whether to play from that: the port,
    /// where it is, how large it is and how large the other one.
    pub packed: Option<(String, PathBuf, u64, u64)>,
    /// What came for these ports wasn't what GitHub had said, so it is asked again before the next try.
    pub doubted: BTreeSet<String>,
    /// GitHub has nothing for these ports yet.
    pub unreleased: BTreeSet<String>,
    pub times: Times,
    pub known: BTreeMap<String, Arc<Known>>,
    /// The last few things that went well, each with a number that grows.
    pub done: Vec<(u64, Done)>,
}

impl State {
    /// The port, if it is really there.
    pub fn installed(&self, id: &str) -> Option<&Installed> {
        self.library.ports.get(id)
    }

    /// A newer release than the one installed.
    pub fn newer(&self, id: &str) -> Option<&Remote> {
        let (remote, installed) = (self.remotes.get(id)?, self.library.ports.get(id)?);
        (remote.version > installed.version).then_some(remote)
    }
}

struct Shared {
    places: Places,
    ports: Vec<Port>,
    /// The launcher as a port of its own, for its updates, and the files of its next version.
    own: Option<Port>,
    own_ready: Mutex<Option<(Installed, Set)>>,
    net: Net,
    /// Held while GitHub is asked, so it is never asked twice at once.
    asking: Mutex<()>,
    state: Mutex<Arc<State>>,
    wake: Box<dyn Fn() + Send + Sync>,
    /// The small things on the disk are done one after the other, in the order they were asked for.
    work: Mutex<Sender<Work>>,
    /// The updates that were begun by themselves since the start, so one that fails isn't begun again and again.
    begun: Mutex<BTreeMap<String, Version>>,
    /// How many of those are still to come.
    waiting: AtomicUsize,
    /// Held while the play time is written down, so an older one never lands on a newer one.
    keeping: Mutex<()>,
    test: Test,
}

/// For the launcher's own test runs with a script at the controls.
#[derive(Clone, Debug, Default)]
pub struct Test {
    /// Games stay silent and behind every other window.
    pub quiet: bool,
    /// More arguments for them.
    pub args: Vec<String>,
}

type Work = Box<dyn FnOnce(&Engine) + Send>;

#[derive(Clone)]
pub struct Engine(Arc<Shared>);

fn memory_path(places: &Places) -> PathBuf {
    places.own_cache.join("github.toml")
}

impl Engine {
    /// Starts it all: puts right what broke off last time, shows what is known, then looks further.
    pub fn start(places: Places, ports: Vec<Port>, own: Option<Port>, net: Net, library_folder: PathBuf, test: Test, wake: impl Fn() + Send + Sync + 'static) -> Engine {
        let mut library = Library::load(&places);
        for (id, folder) in std::mem::take(&mut library.unfinished) {
            log::warn!("{id} was not finished last time");
            let swap = Swap::in_folder(&folder);
            swap.undo();
            if !library.ports.contains_key(&id) {
                swap.remove();
            }
        }
        for (id, i) in &library.ports {
            if Swap::in_folder(&i.folder).undo() {
                log::info!("{id} is as it was");
            }
        }
        let times = Times::load(&places);
        let (work, to_do) = channel::<Work>();
        let engine = Engine(Arc::new(Shared {
            places,
            ports,
            own: own.filter(|p| own_update::installed(p).is_some()),
            own_ready: Mutex::new(None),
            net,
            asking: Mutex::new(()),
            state: Mutex::new(Arc::new(State { library, times, ..State::default() })),
            wake: Box::new(wake),
            work: Mutex::new(work),
            begun: Mutex::new(BTreeMap::new()),
            waiting: AtomicUsize::new(0),
            keeping: Mutex::new(()),
            test,
        }));
        let e = engine.clone();
        std::thread::spawn(move || {
            for job in to_do {
                // One that fails badly must not take all the later ones with it.
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| job(&e))).is_err() {
                    log::error!("something went wrong beside the window");
                }
                e.0.waiting.fetch_sub(1, Ordering::SeqCst);
            }
        });
        engine.refresh();
        engine.save();
        engine.take_up();
        for id in engine.state().library.ports.keys() {
            engine.look_into(id);
        }
        engine.look_at_itself();
        engine.remember(&read_own(&memory_path(&engine.0.places)));
        let e = engine.clone();
        std::thread::spawn(move || {
            e.look(&library_folder);
            loop {
                _ = e.ask(false);
                e.update_by_themselves();
                let since = Instant::now();
                while since.elapsed() < AGAIN {
                    std::thread::sleep(Duration::from_secs(COMING as u64));
                    let s = e.state();
                    // Not beside a game, and nothing is asked once all are out.
                    for r in e.0.ports.iter().filter(|p| s.running.is_empty() && s.unreleased.contains(&p.id)).filter_map(|p| p.repository.as_deref()) {
                        _ = e.ask_about(false, Some(r));
                    }
                }
            }
        });
        engine
    }

    pub fn ports(&self) -> &[Port] {
        &self.0.ports
    }

    pub fn port(&self, id: &str) -> Option<&Port> {
        self.0.ports.iter().find(|p| p.id == id)
    }

    pub fn state(&self) -> Arc<State> {
        self.0.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    fn change<R>(&self, what: impl FnOnce(&mut State) -> R) -> R {
        let r = what(Arc::make_mut(&mut self.0.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)));
        (self.0.wake)();
        r
    }

    fn save(&self) {
        _ = self.state().library.save(&self.0.places);
    }

    /// Compares the library with what is on the disk. A port's own launcher may have updated it, and
    /// the player may have moved or deleted it.
    pub fn refresh(&self) {
        let state = self.state();
        let mut library = state.library.clone();
        let mut taken = Vec::new();
        for p in &self.0.ports {
            let (Some(i), Some(release)) = (library.ports.get_mut(&p.id), p.here()) else { continue };
            if state.jobs.contains_key(&p.id) {
                continue;
            }
            if !i.folder.join(&release.program).is_file() {
                log::info!("{} isn't in its folder any more", p.port);
                if package::version_in(&i.folder, release).is_some() {
                    log::warn!("all but its program is there");
                    taken.push((p.id.clone(), Trouble::ProgramGone(release.program.clone(), i.folder.clone())));
                }
                library.ports.remove(&p.id);
                continue;
            }
            if let Some(now) = package::version_in(&i.folder, release).filter(|v| *v != i.version) {
                log::info!("{} is {now} now, it was {}", p.port, i.version);
                if let Some(seen) = find::look(p, &i.folder) {
                    *i = Installed { origin: i.origin, ..seen };
                }
            }
        }
        let sizes = library.ports.iter().map(|(id, i)| (id.clone(), size_of(&i.folder))).collect();
        let parts = self.0.ports.iter().filter_map(|p| Some((p.id.clone(), self.part(&p.id, &state)?))).collect();
        let changed = library != state.library;
        self.change(|s| {
            s.known.retain(|id, _| library.ports.contains_key(id));
            s.troubles.extend(taken);
            s.library = library;
            s.sizes = sizes;
            s.parts = parts;
        });
        if changed {
            self.save();
        }
    }

    fn part(&self, id: &str, state: &State) -> Option<u64> {
        let name = &state.remotes.get(id)?.zip.name;
        Some(download::part_size(&self.0.places.own_cache.join("downloads").join(name))).filter(|n| *n > 0)
    }

    /// Looks for ports the player has unzipped already.
    fn look(&self, library_folder: &Path) {
        let state = self.state();
        let missing: Vec<&Port> = self.0.ports.iter().filter(|p| p.here().is_some() && !state.library.ports.contains_key(&p.id)).collect();
        if missing.is_empty() {
            return;
        }
        self.change(|s| s.looking = true);
        let found = find::search(&missing, &self.0.places, library_folder);
        self.change(|s| {
            s.looking = false;
            for (id, i) in found {
                if !s.jobs.contains_key(&id) {
                    s.library.ports.entry(id).or_insert(i);
                }
            }
        });
        self.refresh();
        self.save();
        for p in missing.iter().filter(|p| self.state().installed(&p.id).is_some()) {
            self.look_into(&p.id);
        }
        self.find_running();
    }

    /// Adds a port from a folder the player points at.
    pub fn locate(&self, id: &str, folder: &Path) -> Result<(), Trouble> {
        let port = self.port(id).ok_or(Trouble::NotThere)?;
        let found = find::search(&[port], &Places { test_root: Some(PathBuf::new()), ..Places::test("nowhere", Path::new("")) }, folder);
        let (_, i) = found.into_iter().next().ok_or(Trouble::NotThere)?;
        self.change(|s| {
            s.troubles.remove(id);
            s.library.ports.insert(id.to_owned(), i);
        });
        self.refresh();
        self.save();
        self.look_into(id);
        Ok(())
    }

    fn remember(&self, memory: &Memory) {
        let kept = |p: &Port| memory.repositories.get(p.repository.as_ref()?).filter(|k| k.asked > 0);
        let remotes: BTreeMap<String, Remote> = self.0.ports.iter().filter_map(|p| Some((p.id.clone(), github::usable(p, kept(p)?)?))).collect();
        let unreleased = self.0.ports.iter().filter(|p| kept(p).is_some() && !remotes.contains_key(&p.id)).map(|p| p.id.clone()).collect();
        let this: Option<Version> = branding::version().parse().ok();
        let newer = self.0.own.as_ref().and_then(|p| github::usable(p, memory.repositories.get(p.repository.as_ref()?)?)).filter(|r| this.is_some_and(|v| r.version > v));
        let before = self.0.own.as_ref().and_then(own_update::installed).and_then(|i| Swap::in_folder(&i.folder).before()).map(|s| s.version);
        self.change(|s| {
            (s.remotes, s.unreleased) = (remotes, unreleased);
            (s.next.newer, s.next.before) = (newer, before);
        });
        let state = self.state();
        let parts = self.0.ports.iter().filter_map(|p| Some((p.id.clone(), self.part(&p.id, &state)?))).collect();
        self.change(|s| s.parts = parts);
    }

    /// The release to install. What is known already will do, and otherwise GitHub is asked now. `again`: what
    /// came last time wasn't what GitHub had said, so it is asked anew.
    fn latest(&self, port: &Port, again: bool) -> Result<Remote, Trouble> {
        if let Some(r) = self.state().remotes.get(&port.id).filter(|_| !again) {
            return Ok(r.clone());
        }
        self.ask_about(true, port.repository.as_deref())?;
        self.state().remotes.get(&port.id).cloned().ok_or(Trouble::NoRelease)
    }

    /// Asks GitHub for each port's latest release, unless it was asked a moment ago.
    pub fn ask(&self, now: bool) -> Result<(), Trouble> {
        self.ask_about(now, None)
    }

    /// The same for one repository alone.
    fn ask_about(&self, now: bool, only: Option<&str>) -> Result<(), Trouble> {
        let _one = self.0.asking.lock().unwrap();
        let path = memory_path(&self.0.places);
        let mut memory: Memory = read_own(&path);
        let mut went = Ok(());
        let time = jiff::Timestamp::now().as_second();
        let repositories: BTreeSet<&String> = self.0.ports.iter().chain(&self.0.own).filter_map(|p| p.repository.as_ref()).filter(|r| only.is_none_or(|o| o == *r)).collect();
        for r in repositories {
            let kept = memory.repositories.entry(r.clone()).or_default();
            // A clock set back must not stop the asking for good.
            let fresh = if kept.answer.is_some() { FRESH } else { COMING };
            if !now && (0..fresh).contains(&(time - kept.asked)) {
                continue;
            }
            match github::ask(&self.0.net, r, kept) {
                Ok(k) => *kept = k,
                // Without a connection the rest won't answer either, and neither while GitHub asks to
                // wait. What is known stays.
                Err(t) => {
                    log::info!("GitHub can't be asked now: {t}");
                    went = Err(t);
                    break;
                }
            }
        }
        _ = write_own(&path, &memory);
        self.remember(&memory);
        went
    }

    /// The folder a port goes into inside `parent`, with a number added if somebody else's is there.
    pub fn folder_in(&self, port: &Port, parent: &Path) -> PathBuf {
        let theirs = |f: &Path| {
            let Ok(mut dir) = std::fs::read_dir(f) else { return false };
            let own = port.here().map(|r| [r.own.clone(), r.players.clone(), r.required.clone(), r.list.iter().cloned().collect()].concat()).unwrap_or_default();
            dir.any(|_| true) && !std::fs::read_dir(f).into_iter().flatten().flatten().any(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                name == crate::swap::FOLDER || own.iter().any(|o| o.split('/').next().is_some_and(|t| t.eq_ignore_ascii_case(&name)))
            })
        };
        let first = parent.join(&port.port);
        if !theirs(&first) {
            return first;
        }
        (2..).map(|n| parent.join(format!("{} {n}", port.port))).find(|f| !theirs(f)).unwrap_or(first)
    }

    /// Installs a port's latest release into a folder, or updates the one that is there.
    pub fn install(&self, id: &str, folder: PathBuf) {
        let Some(port) = self.port(id).cloned() else { return };
        let cancel = Arc::new(AtomicBool::new(false));
        let mut again = false;
        let begun = self.change(|s| {
            if s.jobs.contains_key(id) {
                return false;
            }
            s.troubles.remove(id);
            again = s.doubted.remove(id);
            s.jobs.insert(id.to_owned(), Working { stage: Stage::Starting, speed: 0.0, cancel: cancel.clone() });
            s.library.unfinished.insert(id.to_owned(), folder.clone());
            true
        });
        if !begun {
            return;
        }
        self.save();
        log::info!("{} goes to {}", port.port, folder.display());
        let e = self.clone();
        std::thread::spawn(move || {
            let now = e.state().library.ports.get(&port.id).filter(|i| i.folder == folder).cloned();
            let pace = Mutex::new(Pace::new());
            let stage = |stage: Stage| {
                if let Some(speed) = pace.lock().unwrap().take(stage) {
                    e.change(|s| {
                        if let Some(j) = s.jobs.get_mut(&port.id) {
                            (j.stage, j.speed) = (stage, speed);
                        }
                    });
                }
            };
            let done = e.latest(&port, again).and_then(|remote| {
                // The saves and settings are backed up before anything of an update moves.
                let first = || e.back_up_first(&port, &folder);
                let job = Job { net: &e.0.net, places: &e.0.places, port: &port, remote: &remote, cancel: &cancel, stage: &stage, first: &first };
                job.run(&folder, now.as_ref())
            });
            e.change(|s| {
                s.jobs.remove(&port.id);
                s.library.unfinished.remove(&port.id);
                match &done {
                    Ok(i) => {
                        s.library.ports.insert(port.id.clone(), i.clone());
                        s.library.declined.remove(&port.id);
                        // Another version may have other shaders.
                        s.shaders.remove(&port.id);
                    }
                    Err(Trouble::Cancelled) => log::info!("{} was stopped", port.port),
                    Err(t) => {
                        log::error!("{} could not be installed: {t}", port.port);
                        s.troubles.insert(port.id.clone(), t.clone());
                        if matches!(t, Trouble::BadDownload | Trouble::NotGenuine) {
                            s.doubted.insert(port.id.clone());
                        }
                    }
                }
            });
            if let (Ok(i), Some(_)) = (&done, &now) {
                e.well(Done::Updated(i.version.clone()));
            }
            e.refresh();
            e.save();
            e.look_into(&port.id);
        });
    }

    fn back_up_first(&self, port: &Port, folder: &Path) -> Result<(), Trouble> {
        let Some(at) = install::places_of(port, &self.0.places, folder) else { return Ok(()) };
        match saves::back_up(port, &self.0.places, &at, Why::BeforeUpdate) {
            Ok(b) => {
                self.copy_backups(port);
                log::info!("{}", if b.is_some() { "saves and settings are backed up" } else { "there is nothing to back up yet" });
                Ok(())
            }
            Err(x) => Err(disk("the saves can't be backed up, so nothing is updated", &x)),
        }
    }

    /// Installs the newer release of a port in its place. It waits until the game is closed.
    pub fn update(&self, id: &str) {
        let state = self.state();
        if let (Some(_), Some(i)) = (state.newer(id), state.installed(id)) {
            self.install(id, i.folder.clone());
        }
    }

    /// Goes back to the version before this one.
    pub fn go_back(&self, id: &str) {
        self.long_work(id, Stage::Unpacking, |e, port, i, at, cancel| {
            install::wait_until_closed(&i.folder, &i.files, cancel, &|s| e.stage(&port.id, s))?;
            e.stage(&port.id, Stage::Unpacking);
            e.back_up_first(port, &i.folder)?;
            let before = Swap::in_folder(&i.folder).before().map(|s| s.version);
            if let Some(saves) = before.and_then(|v| saves::unknown_to(port, at, &v)) {
                // That version would go on with what was left in the usual folder, so the saves come home first.
                if !saves.is_dir() {
                    return Err(Trouble::SavesGone(saves));
                }
                saves::move_to(port, &e.0.places, at, &i.folder, None).map_err(|x| disk("the saves can't come home", &x))?;
            }
            let set = Swap::in_folder(&i.folder).of(port.here().map_or("", |r| &r.program)).back()?;
            log::info!("{} is back at {}", port.port, set.version);
            let left = i.version.clone();
            e.change(|s| {
                s.library.ports.insert(port.id.clone(), Installed { version: set.version.clone(), files: set.files.clone(), ..i.clone() });
                s.library.declined.insert(port.id.clone(), left);
                s.shaders.remove(&port.id);
            });
            e.refresh();
            e.save();
            e.well(Done::Updated(set.version));
            Ok(())
        });
    }

    /// Gets the launcher's own next version. `at_once`: it is put in place and started now. Otherwise it goes in
    /// place when the launcher is closed.
    pub fn update_own(&self, at_once: bool) {
        let state = self.state();
        let Some((port, remote)) = self.0.own.clone().zip(state.next.newer.clone()) else { return };
        let Some(i) = own_update::installed(&port) else { return };
        let cancel = Arc::new(AtomicBool::new(false));
        let begun = self.change(|s| {
            let free = s.next.working.is_none() && !s.next.placed;
            if free {
                s.next.trouble = None;
                s.next.working = Some(Working { stage: Stage::Starting, speed: 0.0, cancel: cancel.clone() });
            }
            free
        });
        if !begun {
            return;
        }
        let e = self.clone();
        std::thread::spawn(move || {
            let pace = Mutex::new(Pace::new());
            let stage = |stage: Stage| {
                if let Some(speed) = pace.lock().unwrap().take(stage) {
                    e.change(|s| {
                        if let Some(w) = &mut s.next.working {
                            (w.stage, w.speed) = (stage, speed);
                        }
                    });
                }
            };
            let job = Job { net: &e.0.net, places: &e.0.places, port: &port, remote: &remote, cancel: &cancel, stage: &stage, first: &|| Ok(()) };
            let ready = e.0.own_ready.lock().unwrap().take().map(|(_, set)| set).filter(|s| s.version == remote.version);
            let done = ready.map_or_else(|| job.prepare(&i.folder), Ok).and_then(|set| {
                if at_once {
                    return job.place(&i.folder, Some(&i), set).map(|_| ());
                }
                log::info!("{} is ready for when the launcher is closed", set.version);
                *e.0.own_ready.lock().unwrap() = Some((i.clone(), set));
                Ok(())
            });
            e.change(|s| {
                s.next.working = None;
                match done {
                    Ok(()) => (s.next.placed, s.next.ready) = (at_once, !at_once),
                    Err(Trouble::Cancelled) => {}
                    Err(t) => {
                        log::error!("the launcher can't be updated: {t}");
                        s.next.trouble = Some(t);
                    }
                }
            });
        });
    }

    pub fn cancel_own(&self) {
        if let Some(w) = &self.state().next.working {
            w.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn dismiss_own(&self) {
        self.change(|s| s.next.trouble = None);
    }

    /// Puts the launcher's version before in place, to be started.
    pub fn own_back(&self) {
        let Some(swap) = self.0.own.as_ref().and_then(own_update::installed).and_then(|_| own_update::swap()) else { return };
        let done = swap.back();
        self.change(|s| match done {
            Ok(_) => s.next.placed = true,
            Err(t) => s.next.trouble = Some(t),
        });
    }

    /// The version that was put in place didn't come up, so this one is put back.
    pub fn own_failed(&self) {
        if let Some(s) = own_update::swap() {
            _ = s.back();
        }
        self.change(|s| {
            s.next.placed = false;
            s.next.trouble = Some(Trouble::CannotStart);
        });
    }

    /// Puts a version that is ready in place, for the next start. When the launcher is closed.
    pub fn place_own(&self) {
        let Some(((i, set), swap)) = self.0.own_ready.lock().unwrap().take().zip(own_update::swap()) else { return };
        let version = set.version.clone();
        let old = Set { version: i.version.clone(), files: i.files.clone() };
        match swap.place(Some(&old), &set) {
            Ok(()) => log::info!("{version} is in place for the next start"),
            Err(t) => log::error!("the next version can't be put in place: {t}"),
        }
    }

    /// Takes away everything the launcher put on this PC: the ports it installed, their settings and with
    /// `with_saves` their saves too, the shortcuts, and all of its own. Ports the player had already stay.
    pub fn remove_everything(&self, with_saves: bool) {
        let e = self.clone();
        std::thread::spawn(move || {
            let state = e.state();
            for (id, i) in &state.library.ports {
                let Some(port) = e.port(id) else { continue };
                e.change(|s| _ = s.jobs.insert(id.clone(), Working { stage: Stage::Removing, speed: 0.0, cancel: Arc::default() }));
                shortcuts::remove(&e.0.places, port.into());
                let done = match i.origin {
                    Origin::Installed => install::uninstall(port, &e.0.places, i, with_saves, &|_| {}),
                    Origin::Found => {
                        Swap::in_folder(&i.folder).forget();
                        Ok(())
                    }
                };
                e.change(|s| _ = s.jobs.remove(id));
                if let Err(t) = done {
                    log::error!("{} can't be removed: {t}", port.port);
                    e.fail(id, t);
                    e.refresh();
                    return;
                }
            }
            shortcuts::remove(&e.0.places, shortcuts::LAUNCHER);
            for f in std::fs::read_dir(&e.0.places.own_cache).into_iter().flatten().flatten().map(|f| f.path()) {
                // Backups are saves too.
                if with_saves || !f.ends_with("backups") {
                    _ = if f.is_dir() { crate::swap::remove_folder(&f) } else { std::fs::remove_file(&f) };
                }
            }
            let left = std::fs::remove_dir(&e.0.places.own_cache).is_err() && e.0.places.own_cache.exists();
            // The usual folder for the ports goes when nothing is in it any more.
            _ = std::fs::remove_dir(e.0.places.default_library());
            // In a portable copy the backups that stay are inside this folder.
            for f in std::fs::read_dir(&e.0.places.own_config).into_iter().flatten().flatten().map(|f| f.path()) {
                if !(left && f == e.0.places.own_cache) {
                    _ = if f.is_dir() { crate::swap::remove_folder(&f) } else { std::fs::remove_file(&f) };
                }
            }
            _ = std::fs::remove_dir(&e.0.places.own_config);
            e.change(|s| s.gone = true);
        });
    }

    /// Whether a port can be kept up to date without asking: only where its releases are signed.
    pub fn can_be_automatic(&self, id: &str) -> bool {
        self.port(id).and_then(Port::here).is_some_and(|r| r.public_key.is_some() && r.signature.is_some())
    }

    pub fn set_automatic(&self, id: &str, on: bool) {
        self.change(|s| if on { s.library.automatic.insert(id.to_owned()) } else { s.library.automatic.remove(id) });
        self.save();
        self.update_by_themselves();
    }

    /// Begins the updates the player wants without being asked. Never while the game runs.
    fn update_by_themselves(&self) {
        let state = self.state();
        for id in &state.library.automatic {
            let Some(new) = state.newer(id).map(|r| r.version.clone()) else { continue };
            let free = !state.running.contains_key(id) && !state.jobs.contains_key(id);
            if !free || !self.can_be_automatic(id) || state.library.declined.get(id) == Some(&new) {
                continue;
            }
            let mut begun = self.0.begun.lock().unwrap();
            if begun.get(id) != Some(&new) {
                begun.insert(id.clone(), new.clone());
                drop(begun);
                log::info!("{id} {new} comes by itself");
                self.update(id);
            }
        }
    }

    pub fn cancel(&self, id: &str) {
        if let Some(j) = self.state().jobs.get(id) {
            j.cancel.store(true, Ordering::Relaxed);
        }
    }

    pub fn fail(&self, id: &str, t: Trouble) {
        self.change(|s| _ = s.troubles.insert(id.to_owned(), t));
    }

    /// Sends away what went wrong.
    pub fn dismiss(&self, id: &str) {
        self.change(|s| _ = s.troubles.remove(id));
    }

    pub fn uninstall(&self, id: &str, with_saves: bool) {
        let state = self.state();
        let (Some(port), Some(installed)) = (self.port(id).cloned(), state.library.ports.get(id).cloned()) else { return };
        if state.jobs.contains_key(id) {
            return;
        }
        self.change(|s| {
            s.troubles.remove(id);
            s.jobs.insert(id.to_owned(), Working { stage: Stage::Removing, speed: 0.0, cancel: Arc::default() });
        });
        let e = self.clone();
        std::thread::spawn(move || {
            let done = install::uninstall(&port, &e.0.places, &installed, with_saves, &|_| {});
            if done.is_ok() {
                shortcuts::remove(&e.0.places, (&port).into());
            }
            e.change(|s| {
                s.jobs.remove(&port.id);
                match done {
                    Ok(()) => {
                        s.library.ports.remove(&port.id);
                        s.library.prepared.remove(&port.id);
                        s.library.automatic.remove(&port.id);
                        s.library.declined.remove(&port.id);
                        s.shaders.remove(&port.id);
                        s.known.remove(&port.id);
                    }
                    Err(t) => {
                        log::error!("{} could not be removed: {t}", port.port);
                        s.troubles.insert(port.id.clone(), t);
                    }
                }
            });
            e.refresh();
            e.save();
        });
    }

    /// Does something on the disk beside the window, after what was asked for before.
    fn later(&self, what: impl FnOnce(&Engine) + Send + 'static) {
        self.0.waiting.fetch_add(1, Ordering::SeqCst);
        if self.0.work.lock().unwrap().send(Box::new(what)).is_err() {
            self.0.waiting.fetch_sub(1, Ordering::SeqCst);
        }
    }

    fn at(&self, port: &Port, i: &Installed) -> Option<Where> {
        install::places_of(port, &self.0.places, &i.folder)
    }

    /// The port's own program, to be asked something.
    fn program<'a>(&'a self, port: &'a Port, i: &'a Installed, at: &'a Where) -> Program<'a> {
        Program { port, folder: &i.folder, at, places: &self.0.places, quiet: self.0.test.quiet }
    }

    /// The port as its version here is, or as the newest one is before it is installed.
    pub fn as_installed(&self, id: &str) -> Option<Port> {
        let port = self.port(id)?;
        Some(self.state().installed(id).map_or_else(|| port.clone(), |i| port.as_of(&i.version)))
    }

    /// The port, where it is, and where it keeps its things.
    fn there(&self, id: &str) -> Option<(Port, Installed, Where)> {
        let i = self.state().installed(id)?.clone();
        let port = self.port(id)?.as_of(&i.version);
        let at = self.at(&port, &i)?;
        Some((port, i, at))
    }

    fn learn(&self, id: &str, what: impl FnOnce(&mut Known)) {
        self.change(|s| what(Arc::make_mut(s.known.entry(id.to_owned()).or_default())));
    }

    /// Reads what an installed game's page shows out of the game's files again.
    pub fn look_into(&self, id: &str) {
        let name = id.to_owned();
        self.later(move |e| {
            let Some((port, i, at)) = e.there(&name) else { return };
            saves::settle(&port, &at);
            put_back(&port, &at);
            let own = game_files::now(&port, &at.player);
            let settings = pc_settings::read(&port, &at.player);
            let bound = keys::read(&port, &at.player);
            let backups = saves::list(&port, &e.0.places, &at, e.state().library.copies.get(&name).map(PathBuf::as_path));
            let any = port.saves.as_ref().is_some_and(|s| saves::any(s, &at));
            let dlss = port.dlss.as_ref().is_some_and(|d| dlss::ready(d, &at, &i.folder));
            let failed = dlss && notes::dlss_failed(&port, &at);
            let files = needed(&port, &i, &at);
            let before = Swap::in_folder(&i.folder).before().map(|s| s.version);
            let (shortcuts, steam) = e.starts((&port).into());
            e.learn(&name, |k| {
                if k.own != own {
                    (k.said, k.missing) = Default::default();
                }
                (k.at, k.own, k.settings, k.keys, k.backups, k.saves, k.dlss, k.dlss_failed, k.files, k.shortcuts, k.before, k.steam) = (Some(at.clone()), own.clone(), settings, bound, backups, any, dlss, failed, files, shortcuts, before, steam);
            });
            let key = port.achievements.as_ref().and_then(|a| e.trophy_key(a, &at));
            let saved = port.saves.as_ref().map_or_else(|| at.player.clone(), |s| saves::folder(s, &at));
            let all = port.achievements.as_ref().and_then(|a| achievements::read(a, &at.player, &saved, &own, key.as_ref(), text::language()));
            let missing = missing(&port, &own);
            e.learn(&name, |k| (k.achievements, k.missing, k.key) = (all, missing, key.is_some()));
            e.go_through(&name);
            // The player's pictures can be many and on a slow drive, so nothing waits for them.
            let e = e.clone();
            std::thread::spawn(move || {
                let sessions = e.state().times.sessions(&name).to_vec();
                let found = shots::find(&port, &i.folder, &at.player, &e.0.places, &sessions);
                e.learn(&name, |k| k.shots = found);
            });
        });
    }

    fn well(&self, what: Done) {
        self.change(|s| {
            let next = s.done.last().map_or(0, |(n, _)| *n) + 1;
            s.done.push((next, what));
            if s.done.len() > 4 {
                s.done.remove(0);
            }
        });
    }

    /// Says what went wrong with something a player asked for.
    fn badly(&self, id: &str, what: &str, e: &std::io::Error) {
        self.fail(id, disk(what, e));
    }

    /// Whether the game's own files may be changed now. The game writes them while it runs.
    fn closed(&self, id: &str) -> bool {
        let closed = !self.state().running.contains_key(id);
        if !closed {
            self.fail(id, Trouble::Running);
        }
        closed
    }

    /// Takes a folder as the player's own copy of the game, once it has passed the port's own rules.
    pub fn choose_game(&self, id: &str, chosen: &Path) {
        let (name, chosen) = (id.to_owned(), chosen.to_path_buf());
        self.dismiss(id);
        self.later(move |e| {
            let Some((port, i, at)) = e.there(&name) else { return };
            let Some(g) = port.game_files.clone() else { return };
            let program = e.program(&port, &i, &at);
            let checked = match (&g.rules, program.check(&chosen, false, &AtomicBool::new(false))) {
                (_, Some(a)) if a.fine() => Ok((chosen.clone(), untested(&a.lines))),
                (_, Some(a)) => Err(if a.lines.is_empty() { vec!["The game's files are incomplete or damaged.".to_owned()] } else { a.lines }),
                (Some(r), None) => game_files::check(&port.game, &g.version, r, &chosen),
                (None, None) => Ok((chosen.clone(), Vec::new())),
            };
            let copy = match checked {
                Ok((copy, said)) => {
                    e.learn(&name, |k| (k.said, k.apart) = (said, None));
                    copy
                }
                Err(w) => {
                    // The update may be somewhere else, and some ports can be told where.
                    let apart = Some(chosen).filter(|_| g.update.is_some() && w.iter().any(|l| l.starts_with("Update ") && l.contains(" is missing")));
                    e.learn(&name, |k| k.apart = apart);
                    return e.fail(&name, Trouble::Copy(w));
                }
            };
            // Some ports keep the game's folder with their settings, and a file without what suits this PC
            // would keep them from choosing that themselves.
            e.suit(&port, &i, &at);
            match e.note_game(&port, &i, &at, &copy) {
                Ok(()) => e.well(Done::GameFound(g.version.clone())),
                Err(x) => return e.badly(&name, "the game folder can't be written down", &x),
            }
            // Others only pick them as the game starts, which needs its folder.
            e.suit_by_start(&port, &i, &at);
            e.look_into(&name);
            e.look_at_shaders(&name);
        });
    }

    /// Writes down where the player's copy is. A port that can be told of an update apart takes the folder around the
    /// game's, and the update's own, for right when it is asked about them, and means the game's near by. It plays only
    /// from that one, so it is asked about what is written down, too.
    fn note_game(&self, port: &Port, i: &Installed, at: &Where, copy: &Path) -> std::io::Result<()> {
        let apart = port.game_files.as_ref().and_then(|g| g.setting.as_ref().zip(g.update.as_ref())).zip(port.settings.as_ref());
        let Some(((game, update), s)) = apart else { return game_files::choose(port, &at.player, copy) };
        let (file, program) = (at.player.join(&s.file), self.program(port, i, at));
        // The update is the one it finds by itself now.
        let note = |f: &Path| pc_settings::put(port, &file, &[(game.as_str(), &f.to_string_lossy()), (update.as_str(), "")]);
        let ids = port.game_files.as_ref().map(|g| g.ids.as_slice()).unwrap_or_default();
        for f in game_files::parts(&game_files::own_folder(ids, copy.to_path_buf())) {
            note(&f)?;
            if program.check_own(false, &AtomicBool::new(false)).is_none_or(|a| a.fine()) {
                return Ok(());
            }
        }
        note(copy)
    }

    /// Tells the port where the game's update is, apart from the game, or that it isn't apart any more. It
    /// counts once the port finds both to be right.
    pub fn choose_update(&self, id: &str, update: Option<&Path>) {
        let (name, update) = (id.to_owned(), update.map(Path::to_path_buf));
        self.dismiss(id);
        self.later(move |e| {
            let Some((port, i, at)) = e.there(&name) else { return };
            let Some((g, key, setting)) = port.game_files.as_ref().and_then(|g| Some((g, g.update.clone()?, g.setting.clone()?))) else { return };
            let Some(file) = port.settings.as_ref().map(|s| at.player.join(&s.file)) else { return };
            let apart = e.state().known.get(&name).and_then(|k| k.apart.clone());
            let Some(game) = apart.or_else(|| game_files::now(&port, &at.player).path().map(Path::to_path_buf)) else { return };
            e.suit(&port, &i, &at);
            let before = [&setting, &key].map(|k| pc_settings::one(&port, &at.player, k).unwrap_or_default());
            let write = |game: &str, update: &str| pc_settings::put(&port, &file, &[(&setting, game), (&key, update)]);
            let new = update.as_ref().map(|u| u.to_string_lossy().into_owned()).unwrap_or_default();
            if let Err(x) = write(&game.to_string_lossy(), &new) {
                return e.badly(&name, "the update's folder can't be written down", &x);
            }
            match e.program(&port, &i, &at).check_own(false, &AtomicBool::new(false)) {
                Some(a) if !a.fine() => {
                    _ = write(&before[0], &before[1]);
                    e.fail(&name, Trouble::Copy(a.lines));
                }
                _ => {
                    e.learn(&name, |k| k.apart = None);
                    e.well(Done::GameFound(g.version.clone()));
                }
            }
            e.look_into(&name);
            e.look_at_shaders(&name);
        });
    }

    /// Makes one archive of the player's copy of the game in this folder. The copy stays as it is.
    pub fn pack_game(&self, id: &str, into: &Path) {
        let into = into.to_path_buf();
        self.long_work(id, Stage::Packing(0.0), move |e, port, _, at, cancel| {
            let Own::Here(from) = game_files::now(port, &at.player) else { return Err(Trouble::NotThere) };
            let to = into.join(format!("{}.zar", from.file_name().unwrap_or_default().to_string_lossy()));
            if launcher_platform::plain(&into).starts_with(launcher_platform::plain(&from)) || to.exists() {
                return Err(Trouble::BadPlace);
            }
            let whole = size_of(&from);
            let free = launcher_platform::free_space(&into).map_err(|x| disk("the free space isn't known", &x))?;
            if free < needed_for_archive(whole) {
                return Err(Trouble::NoSpace(needed_for_archive(whole) - free));
            }
            let last = Mutex::new(Instant::now());
            let size = archive::write(&from, &to, cancel, &|f| {
                let mut last = last.lock().unwrap();
                if last.elapsed() > Duration::from_millis(150) {
                    *last = Instant::now();
                    e.stage(&port.id, Stage::Packing(f));
                }
            });
            let size = size.map_err(|x| if x.kind() == std::io::ErrorKind::Interrupted { Trouble::Cancelled } else { disk("the archive can't be made", &x) })?;
            log::info!("{} MB of the game are {} MB in its archive", whole >> 20, size >> 20);
            e.change(|s| s.packed = Some((port.id.clone(), to, size, whole)));
            Ok(())
        });
    }

    /// Makes a folder of the player's archive of the game again, in this one. The archive stays as it is.
    pub fn unpack_game(&self, id: &str, into: &Path) {
        let into = into.to_path_buf();
        self.long_work(id, Stage::Spreading(0.0), move |e, port, _, at, cancel| {
            let Own::Here(from) = game_files::now(port, &at.player) else { return Err(Trouble::NotThere) };
            let to = into.join(from.file_stem().unwrap_or_default());
            if to.exists() {
                return Err(Trouble::BadPlace);
            }
            let broken = |x: &std::io::Error| {
                log::error!("the archive can't be unpacked: {x}");
                Trouble::Copy(vec!["The game's files are incomplete or damaged.".to_owned()])
            };
            let whole = archive::Archive::open(&from).and_then(|a| a.whole()).map_err(|x| broken(&x))?;
            let free = launcher_platform::free_space(&into).map_err(|x| disk("the free space isn't known", &x))?;
            if free < whole {
                return Err(Trouble::NoSpace(whole - free));
            }
            let last = Mutex::new(Instant::now());
            let done = archive::unpack(&from, &to, cancel, &|f| {
                let mut last = last.lock().unwrap();
                if last.elapsed() > Duration::from_millis(150) {
                    *last = Instant::now();
                    e.stage(&port.id, Stage::Spreading(f));
                }
            });
            done.map_err(|x| match x.kind() {
                std::io::ErrorKind::Interrupted => Trouble::Cancelled,
                std::io::ErrorKind::InvalidData => broken(&x),
                _ => disk("the archive can't be unpacked", &x),
            })?;
            log::info!("the game is a folder again, {} MB", whole >> 20);
            e.change(|s| s.packed = Some((port.id.clone(), to, whole, size_of(&from))));
            Ok(())
        });
    }

    /// The question about the archive has its answer.
    pub fn packed_answered(&self) {
        self.change(|s| s.packed = None);
    }

    /// Moves a port's shaders and logs to another folder, or back to the usual one.
    pub fn move_cache(&self, id: &str, to: Option<PathBuf>) {
        self.long_work(id, Stage::Moving(0.0), move |e, port, _, at, cancel| {
            let own = game_files::now(port, &at.player);
            moving::go(port, &e.0.places, at, own.path(), to.as_deref(), cancel, &|f| e.stage(&port.id, Stage::Moving(f)))?;
            e.well(Done::CacheMoved);
            Ok(())
        });
    }

    /// Where a game or the launcher can be started from: the desktop, the system's menu, and Steam where it is.
    fn starts(&self, what: shortcuts::Entry) -> ([bool; 2], Option<bool>) {
        let p = &self.0.places;
        ([shortcuts::On::Desktop, shortcuts::On::Menu].map(|on| shortcuts::has(p, what, on)), steam::there(p).then(|| steam::has(p, what)))
    }

    /// Changes one of these and says what came of it. By the launcher's own id it is the launcher, otherwise a game.
    fn start_from(&self, id: &str, at: Option<shortcuts::On>, change: impl FnOnce(&Engine, shortcuts::Entry) -> Result<(), Trouble> + Send + 'static) {
        let id = id.to_owned();
        if at.is_none() {
            self.dismiss(&id);
        }
        self.later(move |e| {
            let own = id == branding::ID;
            let what = if own { Some(shortcuts::LAUNCHER) } else { e.port(&id).map(Into::into) };
            let Some(what) = what else { return };
            let trouble = change(e, what).err();
            let (shortcuts, steam) = e.starts(what);
            if own {
                return e.change(|s| s.itself = Itself { shortcuts, steam, trouble: trouble.map(|t| (at, t)) });
            }
            if let Some(t) = trouble {
                e.fail(&id, t);
            }
            e.learn(&id, |k| (k.shortcuts, k.steam) = (shortcuts, steam));
        });
    }

    /// Looks again where the launcher itself can be started from.
    pub fn look_at_itself(&self) {
        self.start_from(branding::ID, None, |_, _| Ok(()));
    }

    /// Makes a shortcut that plays a game or opens the launcher, or takes it away. `picture` is the icon's file.
    pub fn shortcut(&self, id: &str, on: shortcuts::On, there: bool, picture: impl FnOnce() -> Option<Vec<u8>> + Send + 'static) {
        self.start_from(id, Some(on), move |e, what| {
            let picture = if there { picture() } else { None };
            shortcuts::set(&e.0.places, what, on, there, picture.as_deref()).map_err(|x| disk("the shortcut can't be made", &x))
        });
    }

    /// Puts a game or the launcher into Steam's list with its pictures, or takes it out again.
    pub fn in_steam(&self, id: &str, there: bool, pictures: impl FnOnce() -> (Option<steam::Art>, Option<Vec<u8>>) + Send + 'static) {
        self.start_from(id, None, move |e, what| {
            let (art, icon) = if there { pictures() } else { (None, None) };
            let icon = shortcuts::keep_icon(&e.0.places, what, icon.as_deref()).unwrap_or_default();
            steam::set(&e.0.places, what, there, &art.unwrap_or_default(), &icon)?;
            // The word for it is about a game.
            if there && what.id != branding::ID {
                e.well(Done::InSteam);
            }
            Ok(())
        });
    }

    /// Has the port pick the settings that suit this PC where there are none yet and it only does that as the
    /// game starts. (Regaliant 0.3.2 ends after some 20 seconds when it picks them in a start that goes on.)
    fn suit_by_start(&self, port: &Port, i: &Installed, at: &Where) {
        let program = self.program(port, i, at);
        if !program.picks_by_start() || !unset(port, at) || !game_files::now(port, &at.player).ready() {
            return;
        }
        // Without its settings it takes the usual save folder for the one in use, writes that down and copies the
        // saves there from the one it had written down. So it doesn't find that, and it is back afterwards.
        let told = saves_file(port, at);
        let had = told.as_ref().is_some_and(|f| f.exists());
        if let Some(f) = told.as_ref().filter(|_| had)
            && let Err(x) = std::fs::rename(f, beside(f, ASIDE))
        {
            return log::warn!("{} can't be set aside: {x}", f.display());
        }
        let card = pick_anew(port, at, |file| {
            let picked = program.pick_by_start(file);
            if let Some(f) = told.as_ref().filter(|_| !had) {
                _ = std::fs::remove_file(f);
            }
            // Which of several cards it went by isn't known.
            picked.then(|| if let [one] = &program.pc().cards[..] { one.clone() } else { String::new() })
        });
        self.suited(card);
    }

    /// Settings were picked for this graphics card, if its name is known.
    fn suited(&self, card: Option<String>) {
        if let Some(card) = card.filter(|c| !c.is_empty()) {
            self.well(Done::Suited(card));
        }
    }

    /// Writes the settings that suit this PC where there are none yet, as the port's own launcher does.
    fn suit(&self, port: &Port, i: &Installed, at: &Where) {
        put_back(port, at);
        let Some(s) = port.settings.as_ref().filter(|_| unset(port, at)) else { return };
        let program = self.program(port, i, at);
        let pc = Arc::new(program.pc());
        self.learn(&port.id, |k| k.pc = pc.clone());
        if program.writes_itself() {
            return self.suited(pick_anew(port, at, |file| program.write_suiting(file)));
        }
        let Some((set, card)) = program.suits(&pc) else { return };
        let set: Vec<(&str, &str)> = set.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        log::info!("{} settings suit this PC, {} of them", port.port, set.len());
        if let Err(x) = pc_settings::put(port, &at.player.join(&s.file), &set) {
            return self.badly(&port.id, "the first settings can't be written", &x);
        }
        self.suited(Some(card));
    }

    /// Looks what this PC can do, for the settings that depend on it. The port's program says it, once.
    pub fn look_at_pc(&self, id: &str) {
        let name = id.to_owned();
        if self.state().known.get(id).is_some_and(|k| k.pc.known) {
            return;
        }
        self.later(move |e| {
            if e.state().known.get(&name).is_some_and(|k| k.pc.known) || e.state().running.contains_key(&name) {
                return;
            }
            let Some((port, i, at)) = e.there(&name) else { return };
            let pc = Arc::new(e.program(&port, &i, &at).pc());
            // The program opened the graphics card as the game does.
            let failed = notes::dlss_failed(&port, &at);
            e.learn(&name, |k| (k.pc, k.dlss_failed) = (pc, k.dlss && failed));
        });
    }

    /// Reads every byte of the player's copy of the game, which takes its time.
    pub fn check_game(&self, id: &str) {
        self.long_work(id, Stage::CheckingGame, |e, port, i, at, cancel| {
            let Own::Here(copy) = game_files::now(port, &at.player) else { return Err(Trouble::NotThere) };
            if let Some(list) = port.file_list() {
                return match e.what_lacks(port, list, &copy, cancel) {
                    Ok(None) => {
                        e.well(Done::GameThere);
                        Ok(())
                    }
                    Ok(Some(l)) => Err(Trouble::Copy(l.said(&copy))),
                    Err(_) if cancel.load(Ordering::Relaxed) => Err(Trouble::Cancelled),
                    Err(x) => {
                        log::warn!("the game's files can't be gone through: {x}");
                        Err(Trouble::Copy(vec!["The game's files are incomplete or damaged.".to_owned()]))
                    }
                };
            }
            // An update that lies apart is only known to the port's own settings.
            let apart = port.game_files.as_ref().and_then(|g| g.update.as_ref()).and_then(|k| pc_settings::one(port, &at.player, k)).is_some_and(|v| !v.is_empty());
            let program = e.program(port, i, at);
            let answer = if apart { program.check_own(true, cancel) } else { program.check(&copy, true, cancel) };
            if cancel.load(Ordering::Relaxed) {
                return Err(Trouble::Cancelled);
            }
            match answer {
                Some(a) if a.fine() => {
                    e.well(Done::GameWhole);
                    Ok(())
                }
                Some(a) => Err(Trouble::Copy(a.lines)),
                None => Err(Trouble::NotThere),
            }
        });
    }

    /// Goes through a copy by the game's own list of its files, and remembers one that is whole.
    fn what_lacks(&self, port: &Port, list: &FileList, copy: &Path, cancel: &AtomicBool) -> std::io::Result<Option<whole::Lacking>> {
        let since = Instant::now();
        let mark = whole::mark(list, copy);
        let mut files = if copy.is_dir() { Files::Folders(game_files::parts(copy)) } else { Files::open(copy)? };
        let found = whole::lacking(list, &mut files, cancel)?;
        log::info!("{}'s files: {}, gone through in {:.1} s", port.id, found.as_ref().map_or("all there".to_owned(), |l| format!("{} missing", l.files)), since.elapsed().as_secs_f32());
        self.change(|s| match (&found, mark) {
            (None, Some(m)) => _ = s.library.whole.insert(port.id.clone(), m),
            _ => _ = s.library.whole.remove(&port.id),
        });
        self.save();
        Ok(found)
    }

    /// Goes through a copy that wasn't yet, once while the launcher runs, and says what it lacks.
    fn go_through(&self, id: &str) {
        let Some((port, _, at)) = self.there(id) else { return };
        let (Some(list), Own::Here(copy)) = (port.file_list(), game_files::now(&port, &at.player)) else { return };
        let Some(mark) = whole::mark(list, &copy) else { return };
        let new = self.change(|s| {
            let busy = s.jobs.contains_key(id) || s.running.contains_key(id) || s.library.whole.get(id) == Some(&mark);
            !busy && s.gone_through.insert(mark)
        });
        if new {
            let (e, name) = (self.clone(), id.to_owned());
            std::thread::spawn(move || {
                let Some((port, ..)) = e.there(&name) else { return };
                let Some(list) = port.file_list() else { return };
                match e.what_lacks(&port, list, &copy, &AtomicBool::new(false)) {
                    Ok(Some(l)) => e.fail(&name, Trouble::Copy(l.said(&copy))),
                    Ok(None) => {}
                    Err(x) => log::warn!("the game's files can't be gone through: {x}"),
                }
            });
        }
    }

    /// Something that takes minutes beside the window, one at a time for each port.
    fn long_work(&self, id: &str, stage: Stage, what: impl FnOnce(&Engine, &Port, &Installed, &Where, &AtomicBool) -> Result<(), Trouble> + Send + 'static) {
        let Some((port, i, at)) = self.there(id) else { return };
        let cancel = Arc::new(AtomicBool::new(false));
        let begun = self.change(|s| {
            let free = !s.jobs.contains_key(id) && !s.running.contains_key(id);
            if free {
                s.troubles.remove(id);
                s.jobs.insert(id.to_owned(), Working { stage, speed: 0.0, cancel: cancel.clone() });
            }
            free
        });
        if !begun {
            return;
        }
        let e = self.clone();
        std::thread::spawn(move || {
            let done = what(&e, &port, &i, &at, &cancel);
            e.change(|s| {
                s.jobs.remove(&port.id);
                match done {
                    Ok(()) | Err(Trouble::Cancelled) => {}
                    Err(t) => {
                        log::error!("{}: {t}", port.port);
                        s.troubles.insert(port.id.clone(), t);
                    }
                }
            });
            e.look_into(&port.id);
        });
    }

    fn stage(&self, id: &str, stage: Stage) {
        self.change(|s| {
            if let Some(j) = s.jobs.get_mut(id) {
                j.stage = stage;
            }
        });
    }

    /// Asks whether a game's shaders are made. Nothing is made by asking.
    pub fn look_at_shaders(&self, id: &str) {
        let state = self.state();
        let has = self.port(id).and_then(Port::asks).is_some_and(|a| a.shaders.is_some());
        if !has || state.running.contains_key(id) || state.jobs.contains_key(id) || !state.known.get(id).is_some_and(|k| k.own.ready()) || state.shaders.get(id) == Some(&Shaders::Asking) {
            return;
        }
        self.change(|s| _ = s.shaders.insert(id.to_owned(), Shaders::Asking));
        let (e, id) = (self.clone(), id.to_owned());
        std::thread::spawn(move || {
            let made = e.there(&id).and_then(|(port, i, at)| {
                let made = e.program(&port, &i, &at).is_made();
                let failed = notes::dlss_failed(&port, &at);
                e.learn(&id, |k| k.dlss_failed = k.dlss && failed);
                made
            });
            log::info!("{id}'s shaders are {}", match made { Some(true) => "made", Some(false) => "not made yet", None => "not known" });
            e.keep_shaders(&id, match made {
                Some(true) => Shaders::Ready,
                Some(false) => Shaders::Missing,
                // Nothing keeps the player from playing.
                None => Shaders::Nearly,
            });
            if let Some(safe) = e.change(|s| s.pressed.remove(&id)) {
                e.play_on(&id, safe);
            }
        });
    }

    /// Notes how a game's shaders are, for the next start of the launcher too.
    fn keep_shaders(&self, id: &str, now: Shaders) {
        let changed = self.change(|s| {
            s.shaders.insert(id.to_owned(), now);
            if now == Shaders::Missing { s.library.prepared.remove(id) } else { s.library.prepared.insert(id.to_owned()) }
        });
        if changed {
            self.save();
        }
    }

    /// Whether a game's shaders wait to be made, as far as is known. Until it has been asked, it is as it was.
    pub fn unprepared(&self, id: &str) -> bool {
        let state = self.state();
        match state.shaders.get(id).copied().unwrap_or_default() {
            Shaders::Missing => true,
            Shaders::Ready | Shaders::Nearly => false,
            Shaders::Unknown | Shaders::Asking => self.port(id).and_then(Port::asks).is_some_and(|a| a.shaders.is_some()) && !state.library.prepared.contains(id),
        }
    }

    /// Makes a game's shaders for this graphics card. Only the player has that begun, and the game doesn't
    /// start by itself afterwards.
    pub fn prepare(&self, id: &str) {
        self.long_work(id, Stage::Preparing(0.0), |e, port, i, at, cancel| {
            let made = e.program(port, i, at).make(cancel, &|f| e.stage(&port.id, Stage::Preparing(f)));
            log::info!("{}'s shaders: {made:?}", port.port);
            let now = match made {
                Made::All => Shaders::Ready,
                Made::Nearly => Shaders::Nearly,
                Made::Stopped | Made::Cannot(_) => Shaders::Missing,
            };
            e.keep_shaders(&port.id, now);
            match made {
                Made::All => e.well(Done::ShadersReady),
                Made::Cannot(code) => return Err(Trouble::Ended(code)),
                _ => {}
            }
            Ok(())
        });
    }

    /// Fetches NVIDIA's files for DLSS and then switches it on, which is why the player asked.
    pub fn fetch_dlss(&self, id: &str, row: &str, value: &str) {
        let (row, value) = (row.to_owned(), value.to_owned());
        self.long_work(id, Stage::FetchingDlss(0, 0), move |e, port, i, at, cancel| {
            let last = Mutex::new(Instant::now());
            dlss::fetch(&e.0.net, port, at, &i.folder, cancel, &|n, of| {
                let mut last = last.lock().unwrap();
                if last.elapsed() > Duration::from_millis(100) || n == of {
                    *last = Instant::now();
                    e.stage(&port.id, Stage::FetchingDlss(n, of));
                }
            })?;
            notes::try_dlss_again(port, at);
            e.set(&port.id, &row, &value);
            e.well(Done::DlssReady);
            Ok(())
        });
    }

    /// DLSS couldn't start and is chosen once more: the next start tries it as if nothing had been. The port's
    /// look at the graphics card is one, and the player sees nothing of it.
    pub fn try_dlss(&self, id: &str, row: &str, value: &str) {
        let Some((port, _, at)) = self.there(id) else { return };
        if self.closed(id) {
            notes::try_dlss_again(&port, &at);
            self.learn(id, |k| k.dlss_failed = false);
            self.set(id, row, value);
            self.look_at_shaders(id);
        }
    }

    /// Where the launcher keeps the player's trophy key for ports that have no place for it.
    fn own_key(&self) -> PathBuf {
        self.0.places.own_config.join("trophy-key.txt")
    }

    /// A PS4's key opens every PS4 game's trophies, so one given for one of them counts for all.
    fn trophy_key(&self, a: &crate::catalog::Achievements, at: &Where) -> Option<trophies::Key> {
        a.key.as_ref().and_then(|k| trophies::load(&at.player.join(k))).or_else(|| trophies::load(&self.own_key()))
    }

    /// Takes the player's trophy key once it opens the names of this game's trophies.
    pub fn give_key(&self, id: &str, text: &str) {
        self.dismiss(id);
        let Some(key) = trophies::read_key(text) else { return self.fail(id, Trouble::NoKey) };
        let name = id.to_owned();
        self.later(move |e| {
            let Some((port, _, at)) = e.there(&name) else { return };
            if let Own::Here(copy) = game_files::now(&port, &at.player)
                && trophies::fits(&game_files::parts(&copy), &key) == Some(false)
            {
                return e.fail(&name, Trouble::OtherKey);
            }
            let theirs = port.achievements.as_ref().and_then(|a| a.key.as_ref()).map(|k| at.player.join(k));
            let kept = std::iter::once(e.own_key()).chain(theirs).try_for_each(|p| trophies::keep(&p, &key));
            match kept {
                Ok(()) => e.well(Done::KeyKept),
                Err(x) => e.badly(&name, "the trophy key can't be kept", &x),
            }
            e.look_into(&name);
        });
    }

    /// Forgets the player's trophy key, wherever it is.
    pub fn forget_key(&self, id: &str) {
        let name = id.to_owned();
        self.later(move |e| {
            let Some((port, _, at)) = e.there(&name) else { return };
            let theirs = port.achievements.as_ref().and_then(|a| a.key.as_ref()).map(|k| at.player.join(k));
            for p in std::iter::once(e.own_key()).chain(theirs) {
                _ = std::fs::remove_file(p);
            }
            e.look_into(&name);
        });
    }

    /// Gives a control another key or button, or none.
    pub fn bind(&self, id: &str, control: usize, hand: Hand, slot: Option<usize>, input: Option<String>) {
        if !self.may_change(id) {
            return;
        }
        let name = id.to_owned();
        self.later(move |e| {
            let Some((port, _, at)) = e.there(&name) else { return };
            if let Err(x) = keys::give(&port, &at.player, control, hand, slot, input.as_deref()) {
                e.badly(&name, "the key can't be written", &x);
            }
            e.read_again(&port, &at);
        });
    }

    pub fn reset_keys(&self, id: &str) {
        if !self.may_change(id) {
            return;
        }
        let name = id.to_owned();
        self.later(move |e| {
            let Some((port, _, at)) = e.there(&name) else { return };
            match keys::reset(&port, &at.player) {
                Ok(()) => e.well(Done::KeysReset),
                Err(x) => e.badly(&name, "the keys can't be reset", &x),
            }
            e.look_into(&name);
        });
    }

    /// Keeps the saves in another folder from now on, or in the usual one again.
    pub fn move_saves(&self, id: &str, to: Option<PathBuf>) {
        if !self.closed(id) {
            return;
        }
        let name = id.to_owned();
        self.later(move |e| {
            let Some((port, i, at)) = e.there(&name) else { return };
            match saves::move_to(&port, &e.0.places, &at, &i.folder, to.as_deref()) {
                Ok(()) => e.well(Done::SavesMoved),
                Err(x) if x.kind() == std::io::ErrorKind::InvalidInput => e.fail(&name, Trouble::BadPlace),
                Err(x) => e.badly(&name, "the saves can't be kept there", &x),
            }
            e.look_into(&name);
        });
    }

    /// Whether settings and keys may be changed now. Some games take changes while they run.
    fn may_change(&self, id: &str) -> bool {
        self.port(id).and_then(|p| p.settings.as_ref()).is_some_and(|s| s.live) || self.closed(id)
    }

    /// Changes one of the game's settings in its own file. The page shows it at once.
    pub fn set(&self, id: &str, row: &str, value: &str) {
        if !self.may_change(id) {
            return;
        }
        let (name, row, value) = (id.to_owned(), row.to_owned(), value.to_owned());
        self.learn(id, |k| _ = k.settings.insert(row.clone(), value.clone()));
        self.later(move |e| {
            let Some((port, i, at)) = e.there(&name) else { return };
            e.suit(&port, &i, &at);
            log::info!("{} {row} is {value} now", port.port);
            if let Err(x) = pc_settings::write(&port, &at.player, &row, &value) {
                e.badly(&name, "the setting can't be written", &x);
            }
            e.read_again(&port, &at);
        });
    }

    /// Reads a port's settings and keys again after a change. Presets go together with what they set, and a
    /// controller's layout with its buttons. A change the player made meanwhile comes after this one and stays.
    fn read_again(&self, port: &Port, at: &Where) {
        if self.0.waiting.load(Ordering::SeqCst) == 1 {
            let (settings, keys) = (pc_settings::read(port, &at.player), keys::read(port, &at.player));
            self.learn(&port.id, |k| (k.settings, k.keys) = (settings, keys));
        }
    }

    pub fn reset_settings(&self, id: &str) {
        if !self.closed(id) {
            return;
        }
        let name = id.to_owned();
        self.later(move |e| {
            let Some((port, i, at)) = e.there(&name) else { return };
            match pc_settings::reset(&port, &at.player) {
                Ok(_) => {
                    // What suits this PC is chosen anew.
                    e.suit(&port, &i, &at);
                    e.suit_by_start(&port, &i, &at);
                    e.well(Done::SettingsReset);
                }
                Err(x) => e.badly(&name, "the settings can't be reset", &x),
            }
            e.look_into(&name);
        });
    }

    /// Has a second copy of the backups where the player wants one.
    fn copy_backups(&self, port: &Port) {
        let Some(chosen) = self.state().library.copies.get(&port.id).cloned() else { return };
        if let Err(x) = saves::copy(port, &self.0.places, &chosen) {
            log::error!("the backups' second copy can't be made: {x}");
            self.fail(&port.id, Trouble::NoCopy);
        }
    }

    /// The player's folder for a second copy of a game's backups, such as one of OneDrive or Dropbox.
    pub fn set_copies(&self, id: &str, to: Option<PathBuf>) {
        // Among the saves each backup would hold all the copies before it.
        if let (Some(t), Some((port, _, at))) = (&to, self.there(id))
            && let Some(s) = &port.saves
            && launcher_platform::plain(&saves::copies(&port, t)).starts_with(launcher_platform::plain(&saves::folder(s, &at)))
        {
            return self.fail(id, Trouble::BadPlace);
        }
        self.change(|s| match to {
            Some(t) => _ = s.library.copies.insert(id.to_owned(), t),
            None => _ = s.library.copies.remove(id),
        });
        self.save();
        let name = id.to_owned();
        self.dismiss(id);
        self.later(move |e| {
            if let Some(port) = e.port(&name) {
                e.copy_backups(port);
            }
            e.look_into(&name);
        });
    }

    pub fn back_up(&self, id: &str) {
        if !self.closed(id) {
            return;
        }
        let name = id.to_owned();
        self.later(move |e| {
            let Some((port, _, at)) = e.there(&name) else { return };
            match saves::back_up(&port, &e.0.places, &at, Why::ByHand) {
                Ok(Some(_)) => {
                    e.well(Done::BackedUp);
                    e.copy_backups(&port);
                }
                Ok(None) => e.fail(&name, Trouble::NoSaves),
                Err(x) => e.badly(&name, "the saves can't be backed up", &x),
            }
            e.look_into(&name);
        });
    }

    pub fn restore(&self, id: &str, backup: &Backup) {
        if !self.closed(id) {
            return;
        }
        let (name, backup) = (id.to_owned(), backup.clone());
        self.later(move |e| {
            let Some((port, _, at)) = e.there(&name) else { return };
            match saves::restore(&port, &e.0.places, &at, &backup) {
                Ok(()) => {
                    e.well(Done::Restored);
                    e.copy_backups(&port);
                }
                Err(x) => e.badly(&name, "the backup can't be restored", &x),
            }
            e.look_into(&name);
        });
    }

    /// Hands saves from elsewhere to the port, the port's own way.
    pub fn import(&self, id: &str, chosen: &Path) {
        if !self.closed(id) {
            return;
        }
        let (name, chosen) = (id.to_owned(), chosen.to_path_buf());
        self.dismiss(id);
        self.later(move |e| {
            let Some((port, i, at)) = e.there(&name) else { return };
            // Some hand them over by a setting, and with one there a port picks no others.
            e.suit(&port, &i, &at);
            match saves::import(&port, &e.0.places, &at, &chosen) {
                Ok(Taken::None) => e.fail(&name, Trouble::NoSavesThere),
                Ok(Taken::Locked) => e.fail(&name, Trouble::SavesLocked),
                Ok(Taken::Full) => e.fail(&name, Trouble::SavesFull),
                Ok(Taken::Waiting(_)) => e.well(Done::ImportWaits),
                Ok(Taken::In(n)) => e.well(Done::Imported(n)),
                Err(x) => e.badly(&name, "the saves can't be taken in", &x),
            }
            e.look_into(&name);
        });
    }

    /// Play was pressed. `safe` is one start without the player's settings. Without the folder its saves are in the
    /// game isn't started, as it would begin anew.
    pub fn play(&self, id: &str, safe: bool) {
        let Some((port, _, Where { saves: Some(saves), .. })) = self.there(id) else { return self.play_on(id, safe) };
        // A port that is only told a place makes the folder there itself.
        let made = port.keeps().is_some_and(|k| k.saves_file.is_none());
        let (e, id) = (self.clone(), id.to_owned());
        // A drive in the network takes its time to say that it isn't there.
        std::thread::spawn(move || {
            if saves.is_dir() || made && saves.ancestors().last().is_some_and(Path::exists) {
                e.play_on(&id, safe);
            } else {
                log::warn!("the folder with the saves isn't there");
                e.fail(&id, Trouble::SavesGone(saves));
            }
        });
    }

    /// Where the shaders aren't made yet, the launcher asks first.
    fn play_on(&self, id: &str, safe: bool) {
        let state = self.state();
        if state.running.contains_key(id) || !state.known.get(id).is_some_and(|k| k.own.ready()) {
            return;
        }
        let has = self.port(id).and_then(Port::asks).is_some_and(|a| a.shaders.is_some());
        match state.shaders.get(id).copied().unwrap_or_default() {
            _ if !has => self.start_game(id, safe, false),
            Shaders::Ready => self.start_game(id, safe, false),
            Shaders::Nearly => self.start_game(id, safe, true),
            Shaders::Missing => self.change(|s| s.ask_first = Some((id.to_owned(), safe))),
            Shaders::Unknown | Shaders::Asking => {
                self.change(|s| _ = s.pressed.insert(id.to_owned(), safe));
                self.look_at_shaders(id);
                // A graphics driver that doesn't answer keeps nobody from playing.
                let (e, id) = (self.clone(), id.to_owned());
                std::thread::spawn(move || {
                    std::thread::sleep(PATIENCE);
                    if let Some(safe) = e.change(|s| s.pressed.remove(&id)) {
                        e.change(|s| s.ask_first = Some((id, safe)));
                    }
                });
            }
        }
    }

    /// The question about the shaders has its answer.
    pub fn answered(&self) {
        self.change(|s| s.ask_first = None);
    }

    /// Starts the game now, `at_once` though its shaders aren't all made.
    pub fn start_game(&self, id: &str, safe: bool, at_once: bool) {
        let Some((port, i, at)) = self.there(id) else { return };
        // Without any settings yet they are picked first.
        let unset = || port.settings.as_ref().is_some_and(|s| !at.player.join(&s.file).exists());
        if !safe && self.program(&port, &i, &at).picks_by_start() && unset() {
            if !self.change(|s| s.starting.insert(id.to_owned())) {
                return;
            }
            let name = id.to_owned();
            return self.later(move |e| {
                e.suit(&port, &i, &at);
                e.suit_by_start(&port, &i, &at);
                e.look_into(&name);
                e.start_now(&name, safe, at_once);
                e.change(|s| _ = s.starting.remove(&name));
            });
        }
        self.start_now(id, safe, at_once);
    }

    fn start_now(&self, id: &str, safe: bool, at_once: bool) {
        let Some((port, i, _)) = self.there(id) else { return };
        let (Some(release), state) = (port.here(), self.state()) else { return };
        if state.running.contains_key(id) || state.jobs.contains_key(id) || !state.known.get(id).is_some_and(|k| k.own.ready()) {
            return;
        }
        self.dismiss(id);
        let start = port.starts().cloned().unwrap_or_default();
        let mut c = Command::new(i.folder.join(&release.program));
        c.current_dir(&i.folder).args(&start.args).args(start.safe_mode.iter().filter(|_| safe)).args(start.unprepared.iter().filter(|_| at_once)).args(&self.0.test.args);
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        launcher_platform::errors_noted(&mut c);
        // In a test folder its own folders are there too.
        c.envs(self.0.places.for_started_programs());
        if self.0.test.quiet {
            c.envs(&start.quiet).args(&start.quiet_args);
        }
        match c.spawn() {
            Ok(child) => {
                launcher_platform::let_in_front(child.id());
                log::info!("{} {} runs{}", port.port, i.version, if safe { " in safe mode" } else { "" });
                let began = crate::now();
                self.change(|s| {
                    s.running.insert(id.to_owned(), Some(began));
                    s.times.going(id, began, began);
                    // A driver may be new after it, and more is made while it runs.
                    s.shaders.remove(id);
                });
                self.keep_times();
                let (e, id) = (self.clone(), id.to_owned());
                std::thread::spawn(move || e.watch(&id, began, child));
            }
            Err(x) => {
                log::error!("{} can't be started: {x}", port.port);
                self.fail(id, Trouble::CannotStart);
            }
        }
    }

    /// Stays with a game until it ends, and writes the time down once a minute on the way.
    fn watch(&self, id: &str, began: i64, mut child: Child) {
        let mut written = Instant::now();
        let ended = loop {
            match child.try_wait() {
                Ok(None) => {}
                Ok(Some(s)) => break s.code().map(|c| c as u32),
                Err(x) => {
                    log::warn!("the game can't be watched: {x}");
                    break None;
                }
            }
            if written.elapsed() > Duration::from_secs(60) {
                written = Instant::now();
                self.change(|s| s.times.going(id, began, crate::now()));
                self.keep_times();
            }
            std::thread::sleep(Duration::from_millis(200));
        };
        log::info!("the game ended with {ended:?}");
        if let Some(code) = ended.filter(|c| *c != 0 && Some(*c) != self.port(id).and_then(Port::starts).and_then(|s| s.again)) {
            self.note_end(id, child.id(), code, began);
        }
        if ended.is_some() && ended == self.port(id).and_then(Port::starts).and_then(|s| s.again) {
            // It starts itself again in another process, which is waited for like one started elsewhere.
            let since = Instant::now();
            while !self.started_elsewhere(id) && since.elapsed() < Duration::from_secs(60) {
                std::thread::sleep(Duration::from_millis(200));
            }
            return self.wait_for(id);
        }
        self.over(id, began, crate::now(), ended);
    }

    /// Writes into the game's own log how it ended, for a report. What needs no more words the game has said itself.
    fn note_end(&self, id: &str, process: u32, code: u32, began: i64) {
        let Some((port, _, at)) = self.there(id) else { return };
        let words = port.starts().and_then(|s| s.ends.get(&code.to_string()));
        let told = notes::from_outside(code) || words.is_some_and(|w| !w.contains("logs"));
        std::thread::spawn(move || {
            let since = std::time::UNIX_EPOCH + Duration::from_secs(began.max(0) as u64);
            let of_it = |log: &PathBuf| log.metadata().and_then(|m| m.modified()).is_ok_and(|m| m >= since);
            let Some(log) = install::newest_log(&port, &at).filter(of_it) else { return };
            if let Err(x) = ended::note(&log, process, code, told) {
                log::warn!("how the game ended can't be written into its log: {x}");
            }
        });
    }

    /// `ended` is the game's code, which isn't known of one that wasn't the launcher's own child.
    fn over(&self, id: &str, began: i64, at: i64, ended: Option<u32>) {
        if ended.is_some_and(notes::from_outside)
            && let Some((port, _, at)) = self.there(id)
        {
            notes::ended_by_somebody(&port, &at);
        }
        self.change(|s| {
            s.running.remove(id);
            s.times.going(id, began, at);
            s.times.ended(id);
            let played = s.times.total(id);
            s.times.stars.entry(id.to_owned()).or_default().session(played, ended == Some(0));
            if let Some(code) = ended.filter(|c| *c != 0) {
                s.troubles.insert(id.to_owned(), Trouble::Ended(code));
            }
        });
        self.keep_times();
        // It may have changed its settings, saves and achievements.
        self.look_into(id);
        self.look_at_shaders(id);
        self.update_by_themselves();
    }

    /// Sessions that were going on when the launcher was closed. A game that still runs is watched
    /// again, one that doesn't counts for as long as it was last seen.
    fn take_up(&self) {
        let left = self.state().times.running.clone();
        for (id, session) in left {
            if self.started_elsewhere(&id) {
                self.change(|s| _ = s.running.insert(id.clone(), Some(session.start)));
                self.wait_for(&id);
            } else {
                self.change(|s| s.times.ended(&id));
                self.keep_times();
            }
        }
    }

    fn keep_times(&self) {
        let _one = self.0.keeping.lock().unwrap();
        self.state().times.save(&self.0.places);
    }

    /// Notes what came of asking for a star.
    pub fn star(&self, id: &str, what: impl FnOnce(&mut Star)) {
        self.change(|s| what(s.times.stars.entry(id.to_owned()).or_default()));
        self.later(Engine::keep_times);
    }

    /// Whether the game's program runs, whoever started it.
    fn started_elsewhere(&self, id: &str) -> bool {
        let Some((port, i, _)) = self.there(id) else { return false };
        let Some(release) = port.here() else { return false };
        let program = launcher_platform::plain(&i.folder.join(&release.program));
        launcher_platform::processes_in(&i.folder).iter().any(|p| launcher_platform::plain(&p.program) == program)
    }

    /// Looks whether a game runs that the launcher didn't start, for when the player comes back to it.
    pub fn find_running(&self) {
        self.later(|e| {
            let state = e.state();
            // A port that prepares its shaders has its program running too.
            for id in state.library.ports.keys().filter(|id| !state.running.contains_key(*id) && !state.jobs.contains_key(*id) && state.shaders.get(*id) != Some(&Shaders::Asking)) {
                if e.started_elsewhere(id) {
                    log::info!("{id} runs, started elsewhere");
                    e.change(|s| _ = s.running.insert(id.clone(), None));
                    e.wait_for(id);
                }
            }
        });
    }

    /// Waits until a game ends that isn't the launcher's own child.
    fn wait_for(&self, id: &str) {
        let (e, id) = (self.clone(), id.to_owned());
        std::thread::spawn(move || {
            while e.started_elsewhere(&id) {
                std::thread::sleep(Duration::from_secs(2));
                if let Some(Some(began)) = e.state().running.get(&id).copied() {
                    e.change(|s| s.times.going(&id, began, crate::now()));
                }
            }
            match e.state().running.get(&id).copied().flatten() {
                Some(began) => e.over(&id, began, crate::now(), None),
                None => {
                    e.change(|s| _ = s.running.remove(&id));
                    e.look_into(&id);
                }
            }
        });
    }

    /// Asks the running games to close, as their windows' close buttons do (test runs).
    pub fn ask_to_close(&self) {
        let state = self.state();
        for i in state.running.keys().filter_map(|id| state.installed(id)) {
            for p in launcher_platform::processes_in(&i.folder) {
                launcher_platform::ask_to_close(p.id);
            }
        }
    }

    /// Whether the launcher may close now without breaking something off that can't be taken up again.
    pub fn busy(&self) -> bool {
        self.state().jobs.values().any(|j| matches!(j.stage, Stage::Unpacking | Stage::Removing))
    }

    /// Stops what can be stopped and waits for the rest, for closing.
    pub fn finish(&self) {
        for j in self.state().jobs.values() {
            j.cancel.store(true, Ordering::Relaxed);
        }
        let start = Instant::now();
        while (!self.state().jobs.is_empty() || self.0.waiting.load(Ordering::SeqCst) > 0) && start.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(20));
        }
        // A game that goes on without the launcher is counted up to now, and taken up again next time.
        let state = self.state();
        if state.running.values().any(Option::is_some) {
            self.change(|s| {
                for (id, began) in s.running.clone() {
                    if let Some(b) = began {
                        s.times.going(&id, b, crate::now());
                    }
                }
            });
            self.keep_times();
        }
    }
}

/// What a port's program says of a copy it can use, without the line that says so.
fn untested(lines: &[String]) -> Vec<String> {
    lines.iter().filter(|l| l.contains("untested")).cloned().collect()
}

/// Whether a port has no settings yet, or nothing but what a reset leaves in them. Of a file that can't be read
/// nobody knows that.
fn unset(port: &Port, at: &Where) -> bool {
    let Some(s) = &port.settings else { return false };
    let text = match std::fs::read(at.player.join(&s.file)) {
        Ok(b) => String::from_utf8_lossy(&b).into_owned(),
        Err(e) => return e.kind() == std::io::ErrorKind::NotFound,
    };
    let said: Vec<&str> = text.lines().filter_map(|l| l.split_once('=')).map(|(k, _)| k.trim()).collect();
    said.iter().all(|k| s.keeps.iter().any(|o| o.rsplit('.').next().is_some_and(|o| o.eq_ignore_ascii_case(k))))
}

/// What is set aside while a port picks its settings has this behind its name.
const ASIDE: &str = "kept";

/// The file a port writes its save folder down in, if it does.
fn saves_file(port: &Port, at: &Where) -> Option<PathBuf> {
    Some(at.player.join(port.keeps()?.saves_file.as_ref()?))
}

/// Has a port pick its settings into a new file, as it picks none while there is one. What a reset had left in the
/// old one is in the new one afterwards. What `pick` says once they are there.
fn pick_anew(port: &Port, at: &Where, pick: impl FnOnce(&Path) -> Option<String>) -> Option<String> {
    let file = at.player.join(&port.settings.as_ref()?.file);
    let picked = match std::fs::rename(&file, beside(&file, ASIDE)) {
        Err(x) if file.exists() => {
            log::warn!("{}'s settings can't be set aside: {x}", port.port);
            None
        }
        _ => pick(&file),
    };
    put_back(port, at);
    picked
}

/// Puts back what was set aside for that, also when it broke off.
fn put_back(port: &Port, at: &Where) {
    let settings = port.settings.as_ref().map(|s| at.player.join(&s.file));
    for (file, whole) in settings.map(|f| (f, false)).into_iter().chain(saves_file(port, at).map(|f| (f, true))) {
        let aside = beside(&file, ASIDE);
        if !aside.is_file() {
            continue;
        }
        let done = if whole || !file.exists() {
            crate::swap::rename(&aside, &file)
        } else {
            let keeps = port.settings.iter().flat_map(|s| &s.keeps);
            let kept: Vec<(&str, String)> = keeps.filter_map(|k| Some((k.as_str(), pc_settings::line(port, &aside, k)?))).collect();
            let kept: Vec<(&str, &str)> = kept.iter().map(|(k, v)| (*k, v.as_str())).collect();
            pc_settings::put(port, &file, &kept).and_then(|()| std::fs::remove_file(&aside))
        };
        if let Err(x) = done {
            log::error!("{} can't be put back: {x}", aside.display());
        }
    }
}

/// The room an archive of so many bytes may take. Most games come to two thirds.
pub fn needed_for_archive(bytes: u64) -> u64 {
    bytes / 100 * 72
}

/// Of the files a port's settings need, those that are there, in its folder or among NVIDIA's own.
fn needed(port: &Port, i: &Installed, at: &Where) -> BTreeSet<String> {
    let needs = port.settings.iter().flat_map(pc_settings::rows).flat_map(|r| r.needs.values().chain(&r.only).chain(r.idle.iter().filter_map(|i| i.lacks.as_ref())));
    let files = needs.filter_map(|n| if let Need::Files(f) = n { Some(f) } else { None }).flatten();
    let nvidia = |f: &str| port.dlss.as_ref().is_some_and(|d| dlss::has(d, at, &i.folder, f.rsplit('/').next().unwrap_or(f)));
    files.filter(|f| i.folder.join(f).is_file() || nvidia(f)).cloned().collect()
}

/// What the player's copy doesn't have of a game's choices.
fn missing(port: &Port, own: &Own) -> BTreeMap<String, Vec<String>> {
    let rows = port.settings.iter().flat_map(pc_settings::rows).filter_map(|r| Some((r, r.there.as_ref()?)));
    rows.map(|(r, t)| (r.id().to_owned(), r.choices.iter().filter(|(v, _)| (*v != r.default || t.names.contains_key(v)) && game_files::has(own, t, v) == Some(false)).map(|(v, _)| v.clone()).collect())).collect()
}

/// Passes on a stage when it is new, and a download's progress ten times a second, with its speed
/// over the last few seconds.
struct Pace {
    last: Instant,
    stage: Option<std::mem::Discriminant<Stage>>,
    past: Vec<(Instant, u64)>,
    speed: f32,
}

impl Pace {
    fn new() -> Pace {
        Pace { last: Instant::now(), stage: None, past: Vec::new(), speed: 0.0 }
    }

    fn take(&mut self, stage: Stage) -> Option<f32> {
        let now = Instant::now();
        let kind = std::mem::discriminant(&stage);
        let new = self.stage != Some(kind);
        if !new && now - self.last < Duration::from_millis(100) {
            return None;
        }
        (self.last, self.stage) = (now, Some(kind));
        if let Stage::Downloading(done, _) = stage {
            self.past.push((now, done));
            self.past.retain(|(t, _)| now - *t < Duration::from_secs(4));
            let (t, n) = self.past[0];
            let long = (now - t).as_secs_f32();
            if long > 0.4 {
                self.speed = done.saturating_sub(n) as f32 / long;
            }
        }
        Some(self.speed)
    }
}

/// How a port in the library came there, for the window.
pub fn found(i: &Installed) -> bool {
    i.origin == Origin::Found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Regaliant picks its first settings into a new file, and a start that does so writes down another save folder.
    #[test]
    fn what_is_set_aside_for_a_pick_comes_back() {
        let root = std::env::temp_dir().join(format!("launcher-pick-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&root);
        let port = crate::catalog::load().into_iter().find(|p| p.id == "regaliant").unwrap();
        let at = Where { player: root.clone(), cache: root.join("cache"), logs: None, saves: None };
        std::fs::create_dir_all(&root).unwrap();
        let (settings, told) = (root.join("pcsettings.txt"), saves_file(&port, &at).unwrap());
        let read = |f: &Path| std::fs::read_to_string(f).unwrap_or_default();
        let picks = |f: &Path| {
            assert!(!f.exists());
            std::fs::write(f, "Setting_PC_Upscaling = 3\nSetting_PC_SaveFolder = 0\n").unwrap();
            Some("a card".to_owned())
        };
        assert!(unset(&port, &at));
        assert_eq!(pick_anew(&port, &at, picks).as_deref(), Some("a card"));
        assert!(!unset(&port, &at));

        // What a reset leaves goes into the new file. One that picks nothing changes nothing.
        let kept = "Setting_PC_SaveFolder = 1\n";
        std::fs::write(&settings, kept).unwrap();
        assert!(unset(&port, &at));
        assert_eq!(pick_anew(&port, &at, |_| None), None);
        assert_eq!(read(&settings), kept);
        std::fs::write(&told, "D:\\Saves\n").unwrap();
        std::fs::rename(&told, beside(&told, ASIDE)).unwrap();
        pick_anew(&port, &at, |f| {
            std::fs::write(&told, "the usual one\n").unwrap();
            picks(f)
        });
        assert_eq!((read(&settings).contains("Upscaling = 3"), pc_settings::one(&port, &root, "Setting_PC_SaveFolder").as_deref()), (true, Some("1")));
        assert_eq!(read(&told), "D:\\Saves\n");

        // Broken off before anything was picked, and after it.
        for picked in [false, true] {
            std::fs::write(beside(&settings, ASIDE), kept).unwrap();
            std::fs::write(beside(&told, ASIDE), "D:\\Saves\n").unwrap();
            std::fs::write(&told, "the usual one\n").unwrap();
            _ = std::fs::remove_file(&settings);
            if picked {
                picks(&settings);
            }
            put_back(&port, &at);
            assert_eq!((read(&settings).contains("Upscaling"), pc_settings::one(&port, &root, "Setting_PC_SaveFolder").as_deref()), (picked, Some("1")));
            assert_eq!(read(&told), "D:\\Saves\n");
            assert!(!beside(&settings, ASIDE).exists() && !beside(&told, ASIDE).exists());
        }

        // A file nobody can read isn't an empty one.
        std::fs::write(&settings, [0xff, 0xfe, b'S', 0, b'=', 0, b'1', 0]).unwrap();
        assert!(!unset(&port, &at));
        _ = std::fs::remove_dir_all(&root);
    }
}
