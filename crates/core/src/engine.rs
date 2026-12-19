//! The launcher at work: what is installed, what GitHub has, and the jobs going on. The window only
//! looks at its state and asks it for things. Everything slow runs beside the window.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use launcher_platform::Places;

use crate::catalog::Port;
use crate::files::{read_own, size_of, write_own};
use crate::github::{self, Memory, Remote};
use crate::install::{self, Job, Stage};
use crate::library::{Installed, Library, Origin};
use crate::net::Net;
use crate::swap::Swap;
use crate::trouble::Trouble;
use crate::{download, find, package};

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
}

#[derive(Clone)]
pub struct Engine(Arc<Shared>);

fn memory_path(places: &Places) -> PathBuf {
    places.own_cache.join("github.toml")
}

impl Engine {
    /// Starts it all: puts right what broke off last time, shows what is known, then looks further.
    pub fn start(places: Places, ports: Vec<Port>, net: Net, library_folder: PathBuf, wake: impl Fn() + Send + Sync + 'static) -> Engine {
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
        let engine = Engine(Arc::new(Shared { places, ports, net, asking: Mutex::new(()), state: Mutex::new(Arc::new(State { library, ..State::default() })), wake: Box::new(wake) }));
        engine.refresh();
        engine.save();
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
                    Ok(()) => _ = s.library.ports.remove(&port.id),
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
        while !self.state().jobs.is_empty() && start.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(20));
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
