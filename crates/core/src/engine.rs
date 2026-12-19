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
use crate::catalog::Port;
use crate::files::{read_own, size_of, write_own};
use crate::game_files::{self, Own};
use crate::github::{self, Memory, Remote};
use crate::install::{self, Job, Stage, Where};
use crate::library::{Installed, Library, Origin};
use crate::net::Net;
use crate::pc_settings::{self, Values};
use crate::saves::{self, Backup, Why};
use crate::shots::{self, Shot};
use crate::star::Star;
use crate::swap::Swap;
use crate::times::Times;
use crate::trouble::{Trouble, disk};
use crate::{download, find, package, text};

/// GitHub is asked at most once an hour, and while the launcher stays open every four.
const FRESH: i64 = 3600;
const AGAIN: Duration = Duration::from_secs(4 * 3600);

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
    /// The player's own copy of the game.
    pub own: Own,
    pub settings: Values,
    pub achievements: Option<Achievements>,
    /// Whether there are saves.
    pub saves: bool,
    pub backups: Vec<Backup>,
    pub shots: Vec<Shot>,
}

/// Something that went well and is worth a word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done {
    BackedUp,
    Restored,
    SettingsReset,
    /// The port takes the saves in when it starts next.
    ImportWaits,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub library: Library,
    /// The latest release of each port that has one the launcher can use.
    pub remotes: BTreeMap<String, Remote>,
    pub jobs: BTreeMap<String, Working>,
    /// What went wrong last, until it is tried again or sent away.
    pub troubles: BTreeMap<String, Trouble>,
    pub sizes: BTreeMap<String, u64>,
    /// Downloads that were stopped on the way, and how much is there.
    pub parts: BTreeMap<String, u64>,
    /// Looking for ports the player has already.
    pub looking: bool,
    /// Games running now, and since when. A game the player started elsewhere has no time.
    pub running: BTreeMap<String, Option<i64>>,
    pub times: Times,
    pub known: BTreeMap<String, Arc<Known>>,
    /// The last thing that went well, with a number that grows.
    pub done: Option<(u64, Done)>,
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
    net: Net,
    /// Held while GitHub is asked, so it is never asked twice at once.
    asking: Mutex<()>,
    state: Mutex<Arc<State>>,
    wake: Box<dyn Fn() + Send + Sync>,
    /// The small things on the disk are done one after the other, in the order they were asked for.
    work: Mutex<Sender<Work>>,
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
    pub fn start(places: Places, ports: Vec<Port>, net: Net, library_folder: PathBuf, test: Test, wake: impl Fn() + Send + Sync + 'static) -> Engine {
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
            net,
            asking: Mutex::new(()),
            state: Mutex::new(Arc::new(State { library, times, ..State::default() })),
            wake: Box::new(wake),
            work: Mutex::new(work),
            waiting: AtomicUsize::new(0),
            keeping: Mutex::new(()),
            test,
        }));
        let e = engine.clone();
        std::thread::spawn(move || {
            for job in to_do {
                job(&e);
                e.0.waiting.fetch_sub(1, Ordering::SeqCst);
            }
        });
        engine.refresh();
        engine.save();
        engine.take_up();
        for id in engine.state().library.ports.keys() {
            engine.look_into(id);
        }
        engine.remember(&read_own(&memory_path(&engine.0.places)));
        let e = engine.clone();
        std::thread::spawn(move || {
            e.look(&library_folder);
            loop {
                _ = e.ask(false);
                std::thread::sleep(AGAIN);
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
        self.0.state.lock().unwrap().clone()
    }

    fn change<R>(&self, what: impl FnOnce(&mut State) -> R) -> R {
        let r = what(Arc::make_mut(&mut self.0.state.lock().unwrap()));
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
        for p in &self.0.ports {
            let (Some(i), Some(release)) = (library.ports.get_mut(&p.id), p.here()) else { continue };
            if state.jobs.contains_key(&p.id) {
                continue;
            }
            if !i.folder.join(&release.program).is_file() {
                log::info!("{} isn't in its folder any more", p.port);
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
        let remotes = self.0.ports.iter().filter_map(|p| Some((p.id.clone(), github::usable(p, memory.repositories.get(p.repository.as_ref()?)?)?))).collect();
        self.change(|s| s.remotes = remotes);
        let state = self.state();
        let parts = self.0.ports.iter().filter_map(|p| Some((p.id.clone(), self.part(&p.id, &state)?))).collect();
        self.change(|s| s.parts = parts);
    }

    /// The release to install. What is known already will do, and otherwise GitHub is asked now.
    fn latest(&self, port: &Port) -> Result<Remote, Trouble> {
        if let Some(r) = self.state().remotes.get(&port.id) {
            return Ok(r.clone());
        }
        self.ask(true)?;
        self.state().remotes.get(&port.id).cloned().ok_or(Trouble::NoRelease)
    }

    /// Asks GitHub for each port's latest release, unless it was asked a moment ago.
    pub fn ask(&self, now: bool) -> Result<(), Trouble> {
        let _one = self.0.asking.lock().unwrap();
        let path = memory_path(&self.0.places);
        let mut memory: Memory = read_own(&path);
        let mut went = Ok(());
        let time = jiff::Timestamp::now().as_second();
        let repositories: BTreeSet<&String> = self.0.ports.iter().filter_map(|p| p.repository.as_ref()).collect();
        for r in repositories {
            let kept = memory.repositories.entry(r.clone()).or_default();
            // A clock set back must not stop the asking for good.
            if !now && (0..FRESH).contains(&(time - kept.asked)) {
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
            let own = port.here().map(|r| [r.own.clone(), r.players.clone()].concat()).unwrap_or_default();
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
        let begun = self.change(|s| {
            if s.jobs.contains_key(id) {
                return false;
            }
            s.troubles.remove(id);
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
            let done = e.latest(&port).and_then(|remote| {
                let job = Job { net: &e.0.net, places: &e.0.places, port: &port, remote: &remote, cancel: &cancel, stage: &stage };
                job.run(&folder, now.as_ref())
            });
            e.change(|s| {
                s.jobs.remove(&port.id);
                s.library.unfinished.remove(&port.id);
                match done {
                    Ok(i) => _ = s.library.ports.insert(port.id.clone(), i),
                    Err(Trouble::Cancelled) => log::info!("{} was stopped", port.port),
                    Err(t) => {
                        log::error!("{} could not be installed: {t}", port.port);
                        s.troubles.insert(port.id.clone(), t);
                    }
                }
            });
            e.refresh();
            e.save();
            e.look_into(&port.id);
        });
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
            e.change(|s| {
                s.jobs.remove(&port.id);
                match done {
                    Ok(()) => {
                        s.library.ports.remove(&port.id);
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
        Some(install::places_of(port.keeps()?, &self.0.places, &i.folder))
    }

    /// The port, where it is, and where it keeps its things.
    fn there(&self, id: &str) -> Option<(Port, Installed, Where)> {
        let (port, i) = (self.port(id)?.clone(), self.state().installed(id)?.clone());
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
            let own = game_files::now(port.game_files.as_ref(), &at.player);
            let settings = pc_settings::read(&port, &at.player);
            let backups = saves::list(&port, &e.0.places, &at);
            let any = port.saves.as_ref().is_some_and(|s| saves::any(s, &at));
            e.learn(&name, |k| (k.at, k.own, k.settings, k.backups, k.saves) = (Some(at.clone()), own.clone(), settings, backups, any));
            let all = port.achievements.as_ref().and_then(|a| achievements::read(a, &at.player, &own, text::language()));
            e.learn(&name, |k| k.achievements = all);
            // The player's pictures can be many and on a slow drive, so nothing waits for them.
            let e = e.clone();
            std::thread::spawn(move || {
                let sessions = e.state().times.sessions(&name).to_vec();
                let found = shots::find(&port, &i.folder, &e.0.places, &sessions);
                e.learn(&name, |k| k.shots = found);
            });
        });
    }

    fn well(&self, what: Done) {
        self.change(|s| s.done = Some((s.done.map_or(0, |(n, _)| n) + 1, what)));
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
            let Some((port, _, at)) = e.there(&name) else { return };
            let Some(g) = &port.game_files else { return };
            match game_files::check(g, &chosen) {
                Ok(copy) => match game_files::choose(g, &at.player, &copy) {
                    Ok(()) => e.look_into(&name),
                    Err(x) => e.badly(&name, "the game folder can't be written down", &x),
                },
                Err(w) => e.fail(&name, Trouble::Copy(w)),
            }
        });
    }

    /// Changes one of the game's settings in its own file. The page shows it at once.
    pub fn set(&self, id: &str, row: &str, value: &str) {
        if !self.closed(id) {
            return;
        }
        let (name, row, value) = (id.to_owned(), row.to_owned(), value.to_owned());
        self.learn(id, |k| _ = k.settings.insert(row.clone(), value.clone()));
        self.later(move |e| {
            let Some((port, _, at)) = e.there(&name) else { return };
            log::info!("{} {row} is {value} now", port.port);
            if let Err(x) = pc_settings::write(&port, &at.player, &row, &value) {
                e.badly(&name, "the setting can't be written", &x);
            }
            // Presets and what they set go together, so all of them are read again. A change the
            // player made meanwhile comes after this one and stays.
            if e.0.waiting.load(Ordering::SeqCst) == 1 {
                let now = pc_settings::read(&port, &at.player);
                e.learn(&name, |k| k.settings = now);
            }
        });
    }

    pub fn reset_settings(&self, id: &str) {
        if !self.closed(id) {
            return;
        }
        let name = id.to_owned();
        self.later(move |e| {
            let Some((port, _, at)) = e.there(&name) else { return };
            match pc_settings::reset(&port, &at.player) {
                Ok(_) => e.well(Done::SettingsReset),
                Err(x) => e.badly(&name, "the settings can't be reset", &x),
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
                Ok(Some(_)) => e.well(Done::BackedUp),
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
                Ok(()) => e.well(Done::Restored),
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
            let Some((port, _, at)) = e.there(&name) else { return };
            match saves::import(&port, &e.0.places, &at, &chosen) {
                Ok(0) => e.fail(&name, Trouble::NoSavesThere),
                Ok(_) => e.well(Done::ImportWaits),
                Err(x) => e.badly(&name, "the saves can't be taken in", &x),
            }
            e.look_into(&name);
        });
    }

    /// Starts the game, `safe` for once without the player's settings.
    pub fn play(&self, id: &str, safe: bool) {
        let Some((port, i, _)) = self.there(id) else { return };
        let (Some(release), state) = (port.here(), self.state()) else { return };
        if state.running.contains_key(id) || state.jobs.contains_key(id) || !state.known.get(id).is_some_and(|k| k.own.ready()) {
            return;
        }
        self.dismiss(id);
        let start = port.starts().cloned().unwrap_or_default();
        let mut c = Command::new(i.folder.join(&release.program));
        c.current_dir(&i.folder).args(&start.args).args(start.safe_mode.iter().filter(|_| safe)).args(&self.0.test.args);
        c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        // In a test folder its own folders are there too.
        c.envs(self.0.places.for_started_programs());
        if self.0.test.quiet {
            c.envs(&start.quiet);
        }
        match c.spawn() {
            Ok(child) => {
                log::info!("{} {} runs{}", port.port, i.version, if safe { " in safe mode" } else { "" });
                let began = crate::now();
                self.change(|s| {
                    s.running.insert(id.to_owned(), Some(began));
                    s.times.going(id, began, began);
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
        self.over(id, began, crate::now(), ended);
    }

    /// `ended` is the game's code, which isn't known of one that wasn't the launcher's own child.
    fn over(&self, id: &str, began: i64, at: i64, ended: Option<u32>) {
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
            for id in state.library.ports.keys().filter(|id| !state.running.contains_key(*id)) {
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
