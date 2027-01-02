//! Installing a port, putting it aside again, and where it keeps its things on this PC.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use launcher_platform::Places;
use zip::ZipArchive;

use crate::catalog::{Keeps, Port, Release};
use crate::download;
use crate::github::Remote;
use crate::library::{Installed, Origin};
use crate::net::{Net, Remotely};
use crate::package::{self, belongs};
use crate::swap::{Set, Swap, remove_file, remove_folder};
use crate::trouble::{Trouble, disk};

/// How far an install is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Stage {
    Starting,
    /// Bytes there, bytes in all.
    Downloading(u64, u64),
    Checking,
    Unpacking,
    /// All of it is ready, and the game is still open.
    Waiting,
    Removing,
    /// Everything in the player's copy of the game is read.
    CheckingGame,
    /// The shaders are made for this graphics card, from 0 to 1.
    Preparing(f32),
    /// NVIDIA's files for DLSS come. Bytes there, bytes in all.
    FetchingDlss(u64, u64),
    /// Shaders and logs go to another folder, and a copy of the game into one file, from 0 to 1.
    Moving(f32),
    Packing(f32),
    /// The other way round, one file into a folder again.
    Spreading(f32),
}

impl Stage {
    /// Whether the port's own files change meanwhile.
    pub fn changes_the_port(&self) -> bool {
        matches!(self, Stage::Starting | Stage::Downloading(..) | Stage::Checking | Stage::Unpacking | Stage::Waiting | Stage::Removing)
    }
}

/// Room left free beyond what the files need, so the drive is never filled to the brim.
const SPARE: u64 = 200 << 20;

pub struct Job<'a> {
    pub net: &'a Net,
    pub places: &'a Places,
    pub port: &'a Port,
    pub remote: &'a Remote,
    pub cancel: &'a AtomicBool,
    pub stage: &'a (dyn Fn(Stage) + Sync),
    /// Done once all is ready, before the first file of a version that is there already moves.
    pub first: &'a (dyn Fn() -> Result<(), Trouble> + Sync),
}

impl Job<'_> {
    fn zip_path(&self) -> PathBuf {
        self.places.own_cache.join("downloads").join(&self.remote.zip.name)
    }

    /// How many bytes the files take once they are unpacked, read from the zip's list of contents
    /// before any of it is downloaded.
    fn unpacked(&self, release: &Release) -> Result<u64, Trouble> {
        let far = Remotely::new(self.net, &self.remote.zip.url, self.remote.zip.size);
        let mut zip = ZipArchive::new(far).map_err(|e| {
            log::warn!("the zip's list of contents can't be read yet: {e}");
            Trouble::Offline
        })?;
        package::contents(&mut zip, release).map(|c| c.bytes).map_err(|e| {
            log::error!("the zip is refused: {e}");
            Trouble::BadDownload
        })
    }

    /// Fails with how much is missing when the drives don't have room for it all.
    fn room(&self, folder: &Path, unpacked: u64) -> Result<(), Trouble> {
        let zip = self.zip_path();
        let left = if zip.is_file() { 0 } else { self.remote.zip.size.saturating_sub(download::part_size(&zip)) };
        let mut wants = vec![(zip.as_path(), left), (folder, unpacked)];
        if launcher_platform::same_drive(&zip, folder) {
            wants = vec![(folder, left + unpacked)];
        }
        for (place, bytes) in wants {
            let free = launcher_platform::free_space(place).map_err(|e| disk("the free space isn't known", &e))?;
            log::info!("{} MB needed, {} MB free", bytes >> 20, free >> 20);
            if free < bytes + SPARE {
                return Err(Trouble::NoSpace(bytes + SPARE - free));
            }
        }
        Ok(())
    }

    /// Downloads the release, checks it, and puts it into the folder in place of `now`.
    pub fn run(&self, folder: &Path, now: Option<&Installed>) -> Result<Installed, Trouble> {
        // The folders that are only made now go again if it comes to nothing.
        let made: Vec<PathBuf> = folder.ancestors().take_while(|f| !f.exists()).map(Path::to_path_buf).collect();
        let done = self.prepare(folder).and_then(|set| {
            wait_until_closed(folder, now.map_or(&[], |n| &n.files), self.cancel, self.stage)?;
            if now.is_some() {
                (self.first)()?;
            }
            (self.stage)(Stage::Unpacking);
            self.place(folder, now, set)
        });
        if done.is_err() {
            _ = remove_folder(&folder.join(crate::swap::FOLDER).join("new"));
            if !made.is_empty() {
                Swap::in_folder(folder).remove();
                for f in &made {
                    _ = std::fs::remove_dir(f);
                }
            }
        }
        done
    }

    /// Downloads the release, checks it, and has its files ready in the folder, beside those that are there.
    pub fn prepare(&self, folder: &Path) -> Result<Set, Trouble> {
        let release = self.port.here().ok_or(Trouble::NoRelease)?;
        (self.stage)(Stage::Starting);
        let unpacked = self.unpacked(release)?;
        self.room(folder, unpacked)?;

        // The signature comes first. Without it there is no use in the rest.
        let signature = match (&self.remote.signature, &release.public_key) {
            (Some(s), Some(k)) => {
                let key = package::key(k).ok_or(Trouble::NotGenuine)?;
                let (mut answer, _) = self.net.get(&s.url, &[])?;
                if answer.status().as_u16() != 200 {
                    return Err(crate::net::refused(&answer));
                }
                let bytes = answer.body_mut().with_config().limit(1024).read_to_vec().map_err(|_| Trouble::Offline)?;
                Some((key, bytes))
            }
            (None, None) => None,
            _ => return Err(Trouble::NotGenuine),
        };
        let total = self.remote.zip.size;
        let zip = self.zip_path();
        if !zip.is_file() {
            download::fetch(self.net, &self.remote.zip, &zip, self.cancel, &mut |n| (self.stage)(Stage::Downloading(n, total)))?;
        }
        (self.stage)(Stage::Checking);
        let signed = signature.as_ref().map(|(k, s)| (k, s.as_slice()));
        package::genuine(&zip, signed, self.remote.zip.digest.as_deref(), self.cancel, &mut |_| {}).inspect_err(|e| {
            if *e != Trouble::Cancelled {
                download::forget(&zip);
            }
        })?;
        log::info!("{} passed its checks", self.remote.zip.name);

        (self.stage)(Stage::Unpacking);
        let ready = || {
            let new = Swap::in_folder(folder).fresh()?;
            let contents = package::unpack(&zip, &new, release, self.cancel, &mut |_, _| {})?;
            match package::version_in(&new, release) {
                Some(v) if v == self.remote.version => Ok(Set { version: v, files: contents.names() }),
                v => {
                    log::error!("the zip says it is {v:?}, the release {}", self.remote.version);
                    Err(Trouble::BadDownload)
                }
            }
        };
        ready().inspect_err(|e| {
            if *e == Trouble::BadDownload {
                download::forget(&zip);
            }
        })
    }

    /// Puts files that are ready in place of those that are there.
    pub fn place(&self, folder: &Path, now: Option<&Installed>, set: Set) -> Result<Installed, Trouble> {
        let old = now.map(|n| Set { version: n.version.clone(), files: n.files.clone() });
        let program = self.port.here().map_or("", |r| &r.program);
        Swap::in_folder(folder).of(program).place(old.as_ref(), &set)?;
        log::info!("{} {} is in place", self.port.port, set.version);
        download::forget(&self.zip_path());
        Ok(Installed { folder: folder.to_path_buf(), version: set.version, origin: now.map_or(Origin::Installed, |n| n.origin), files: set.files })
    }
}

/// Whether one of a port's own programs runs. Others may run from below its folder, the launcher itself too where
/// a port was unpacked right into the downloads.
fn runs(folder: &Path, files: &[String]) -> bool {
    let all = launcher_platform::processes_in(folder);
    all.iter().any(|p| files.iter().any(|f| launcher_platform::plain(&folder.join(f)) == launcher_platform::plain(&p.program)))
}

/// Waits until none of a port's programs runs. That may be the game, and also the port's program that is
/// answering a question of the launcher's own.
pub fn wait_until_closed(folder: &Path, files: &[String], cancel: &AtomicBool, stage: &dyn Fn(Stage)) -> Result<(), Trouble> {
    let since = Instant::now();
    while runs(folder, files) {
        if cancel.load(Ordering::Relaxed) {
            return Err(Trouble::Cancelled);
        }
        // An answer takes a second or two. What takes longer is the game.
        if since.elapsed() > ANSWERS {
            stage(Stage::Waiting);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}

const ANSWERS: Duration = Duration::from_millis(2500);

/// Where an installed port keeps its things right now.
#[derive(Clone, Debug, PartialEq)]
pub struct Where {
    pub player: PathBuf,
    pub cache: PathBuf,
    pub logs: Option<PathBuf>,
    /// The folder its saves are in, where that isn't in the player folder.
    pub saves: Option<PathBuf>,
}

/// The first line of a small text file, without the marks an editor may put before it.
pub fn first_line(path: &Path) -> Option<String> {
    let text = std::fs::read(path).ok().filter(|b| b.len() < 64 << 10)?;
    let text = String::from_utf8_lossy(&text);
    Some(text.trim_start_matches('\u{feff}').lines().next()?.trim().to_owned()).filter(|l| !l.is_empty())
}

/// A place of an entry with the player's own folders filled in.
fn filled(t: &str, places: &Places, folder: &Path) -> PathBuf {
    let mut p = t.to_owned();
    for (k, v) in [("{roaming}", &places.roaming), ("{local}", &places.local), ("{documents}", &places.documents), ("{saved-games}", &places.saved_games)] {
        p = p.replace(k, &v.to_string_lossy());
    }
    native(&p.replace("{folder}", &folder.to_string_lossy()))
}

/// A path of an entry as the system writes it.
fn native(p: &str) -> PathBuf {
    PathBuf::from(p.replace('/', std::path::MAIN_SEPARATOR_STR))
}

/// Where a port has its shaders and logs unless the player moved them.
pub fn usual_cache(port: &Port, places: &Places) -> Option<PathBuf> {
    Some(filled(&port.keeps()?.cache, places, Path::new("")))
}

/// Where a port in this folder keeps its things.
pub fn places_of(port: &Port, places: &Places, folder: &Path) -> Option<Where> {
    let keeps: &Keeps = port.keeps()?;
    let fill = |t: &str| filled(t, places, folder);
    let portable = keeps.portable.as_ref().filter(|p| folder.join(&p.file).is_file());
    let player = portable.map_or_else(|| fill(&keeps.player), |p| fill(&p.folder));
    let mut cache = portable.map_or_else(|| fill(&keeps.cache), |p| fill(&p.folder));
    if let Some(m) = keeps.cache_moved.as_ref().filter(|_| portable.is_none())
        && let Ok(text) = std::fs::read_to_string(player.join(&m.file))
        && let Some(path) = text.trim_start_matches('\u{feff}').lines().filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == m.key).map(|(_, v)| v.trim())
        && Path::new(path).is_absolute()
    {
        cache = native(&m.folder.replace("{path}", path));
    }
    let noted = keeps.saves_setting.as_ref().and_then(|s| s.noted.as_ref());
    let by_file = keeps.saves_file.as_ref().and_then(|f| first_line(&player.join(f))).map(PathBuf::from);
    let by_setting = || {
        let s = keeps.saves_setting.as_ref()?;
        let v = crate::pc_settings::one(port, &player, &s.key).filter(|v| *v != s.usual)?;
        match noted {
            Some(n) => crate::noted::own(n, &player).filter(|_| v == n.word),
            None => Path::new(&v).is_absolute().then(|| s.within(&v)),
        }
    };
    let usual = port.saves.as_ref().map(|s| player.join(&s.folder));
    let is_usual = |s: &Path| usual.as_ref().is_some_and(|u| launcher_platform::plain(s) == launcher_platform::plain(u) || keeps.saves_file.is_some() && crate::noted::at_home(noted, &player, u, s));
    let saves = by_file.or_else(by_setting).filter(|s| s.is_absolute() && !is_usual(s));
    let logs = keeps.logs.as_ref().map(|l| cache.join(l));
    Some(Where { player, cache, logs, saves })
}

/// The folders of a port's sessions in its logs, which are named by their time.
pub fn sessions(logs: &Path) -> BTreeSet<PathBuf> {
    let all = std::fs::read_dir(logs).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir()));
    all.filter(|e| e.file_name().to_string_lossy().starts_with(|c: char| c.is_ascii_digit())).map(|e| e.path()).collect()
}

/// The log of a port's last session, which is what a report needs. None before the game was ever played. What else the
/// port writes there, such as of its shaders, is no session.
pub fn newest_log(port: &Port, at: &Where) -> Option<PathBuf> {
    let after = port.keeps()?.log.as_ref()?.strip_prefix("{stamp}")?;
    let all = std::fs::read_dir(at.logs.as_ref()?).ok()?.flatten().filter_map(|e| {
        let name = e.file_name().into_string().ok()?;
        let log = match after.strip_prefix('/') {
            Some(file) => e.path().join(file),
            None => Some(e.path()).filter(|_| name.ends_with(after))?,
        };
        (name.starts_with(|c: char| c.is_ascii_digit()) && log.is_file()).then_some((name, log))
    });
    all.max().map(|(_, log)| log)
}

/// Removes a port. Its settings go with it, its saves only when the player said so. The player's own
/// files in its folder, the game's files and add-ons always stay.
pub fn uninstall(port: &Port, places: &Places, installed: &Installed, with_saves: bool, stage: &dyn Fn(Stage)) -> Result<(), Trouble> {
    stage(Stage::Removing);
    let since = Instant::now();
    while runs(&installed.folder, &installed.files) {
        if since.elapsed() > 2 * ANSWERS {
            return Err(Trouble::Running);
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let release = port.here().ok_or(Trouble::NotThere)?;
    let swap = Swap::in_folder(&installed.folder);
    if let Some((keeps, at)) = port.keeps().zip(places_of(port, places, &installed.folder)) {
        clear(&at.cache, &keeps.caches, &keeps.never, places);
        clear(&at.player, &keeps.settings, &keeps.never, places);
        if with_saves {
            if at.saves.is_some() {
                // It may hold other things of the player's. Only what is known as a save goes, and the port's backups of it.
                crate::saves::remove(port, &at);
            }
            clear(&at.player, &keeps.saves, &keeps.never, places);
            _ = remove_folder(&crate::saves::own_folder(places, &port.id));
        }
        for f in [&at.cache, &at.player] {
            _ = std::fs::remove_dir(f);
        }
        if let Some(p) = keeps.portable.as_ref().filter(|_| !at.player.exists()) {
            _ = std::fs::remove_file(installed.folder.join(&p.file));
        }
    }
    // The program itself goes last, so a failure on the way leaves something to try again with.
    let mut files = installed.files.clone();
    files.sort_by_key(|f| *f == release.program);
    for f in &files {
        if !belongs(&release.players, f) {
            remove_file(&installed.folder.join(f)).map_err(|e| disk(&format!("{f} can't be removed"), &e))?;
        }
    }
    swap.tidy(&installed.files);
    swap.remove();
    log::info!("{} is removed{}", port.port, if with_saves { " with its saves" } else { "" });
    Ok(())
}

/// Removes what a folder holds of a list of names, and nothing that is or holds something protected.
pub(crate) fn clear(folder: &Path, names: &[String], never: &[String], places: &Places) {
    // One of the player's own big folders is never the port's, whatever a file says.
    let theirs = [&places.home, &places.roaming, &places.local, &places.documents, &places.saved_games, &places.downloads, &places.desktop];
    if folder.parent().is_none() || theirs.iter().any(|t| t.starts_with(folder)) {
        log::error!("{} isn't a port's folder", folder.display());
        return;
    }
    let Ok(dir) = std::fs::read_dir(folder) else { return };
    for e in dir.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if !belongs(names, &name) || belongs(never, &name) {
            continue;
        }
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_dir() && holds(&e.path(), never) {
            log::info!("{name} stays, it holds something of the player's");
            continue;
        }
        let gone = if kind.is_dir() { remove_folder(&e.path()) } else { remove_file(&e.path()) };
        if let Err(e) = gone {
            log::warn!("{name} can't be removed: {e}");
        }
    }
}

fn holds(folder: &Path, never: &[String]) -> bool {
    let Ok(dir) = std::fs::read_dir(folder) else { return false };
    dir.flatten().any(|e| belongs(never, &e.file_name().to_string_lossy()) || (e.file_type().is_ok_and(|t| t.is_dir()) && holds(&e.path(), never)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(root: &Path, files: &[&str]) {
        for f in files {
            std::fs::create_dir_all(root.join(f).parent().unwrap()).unwrap();
            std::fs::write(root.join(f), f).unwrap();
        }
    }

    #[test]
    fn the_newest_log_is_the_one_of_the_last_session() {
        let root = std::env::temp_dir().join(format!("launcher-logs-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&root);
        for (id, old, newest, other) in [
            ("regaliant", "20261230-193639/dsport.log", "20270101-080000/dsport.log", "checks/20270102-090000/dsport.log"),
            ("sotc", "20261230-193639/sotc.log", "20270101-080000/sotc.log", "20270102-090000/crash.txt"),
            ("tlg", "20261230-193639/tlg.log", "20270101-080000/tlg.log", "notes.txt"),
            ("iss", "20261230-193639.log", "20270101-080000.log", "prepare.log"),
            ("ifl", "20261230-193639.log", "20270101-080000.log", "20270102-090000.txt"),
        ] {
            let port = crate::catalog::load().into_iter().find(|p| p.id == id).unwrap();
            let logs = root.join(id);
            let at = Where { player: root.clone(), cache: root.clone(), logs: Some(logs.clone()), saves: None };
            assert_eq!(newest_log(&port, &at), None, "{id}");
            put(&logs, &[old, newest, other]);
            assert_eq!(newest_log(&port, &at), Some(newest.split('/').fold(logs, |p, n| p.join(n))), "{id}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Regaliant's own entry, against folders like a player's.
    #[test]
    #[cfg(windows)]
    fn an_uninstall_takes_only_what_is_the_ports() {
        let root = std::env::temp_dir().join(format!("launcher-uninstall-{}", std::process::id()));
        for portable in [false, true] {
            for with_saves in [false, true] {
                _ = std::fs::remove_dir_all(&root);
                let places = Places::test("Name", &root);
                places.prepare_test().unwrap();
                let port = crate::catalog::load().into_iter().find(|p| p.id == "regaliant").unwrap();
                let folder = places.home.join("Games/Regaliant");
                let player = if portable { folder.join("user") } else { places.roaming.join("Regaliant") };
                let cache = if portable { folder.join("user") } else { root.join("elsewhere/Regaliant") };
                let files = port.here().unwrap().own.clone();
                put(&folder, &files.iter().map(String::as_str).collect::<Vec<_>>());
                put(&folder, &["upscalers/nvngx_dlss.dll", "notes.txt"]);
                put(&player, &["pcsettings.txt", "pcsettings.txt.bak", "controls.txt", "saves/1/x", "save-backups/y", "PS5 Saves (imported 1)/z", "achievements.txt", "mine.txt", "game.zar"]);
                put(&cache, &["logs/1/dsport.log", "shaders/a", "shaders-old/a", "Add-ons/pack", "runtime/game/eboot.bin"]);
                let docs = places.documents.join("My Games/Demon's Souls");
                let (save, backup) = (docs.join("saves/1/PPSA01341/SAVEDATA0PlayerProfile0/USR-DATA"), docs.join("save-backups/1/PPSA01341/SAVEDATA0PlayerProfile0/20261216-080132/USR-DATA"));
                put(&docs, &["saves/holiday.txt", "other.txt"]);
                [&save, &backup].iter().for_each(|f| put(f.parent().unwrap(), &["USR-DATA"]));
                std::fs::write(player.join("save-folder.txt"), docs.join("saves").to_string_lossy().as_bytes()).unwrap();
                if portable {
                    std::fs::write(folder.join("portable.txt"), "").unwrap();
                } else {
                    std::fs::write(player.join("cache-folder.txt"), format!("folder = {}\n", root.join("elsewhere").display())).unwrap();
                }
                let installed = Installed { folder: folder.clone(), version: "0.2.3".parse().unwrap(), origin: Origin::Installed, files };
                let at = places_of(&port, &places, &folder).unwrap();
                assert_eq!((&at.player, &at.cache), (&player, &cache));
                assert_eq!(at.saves.as_deref(), Some(docs.join("saves").as_path()));
                uninstall(&port, &places, &installed, with_saves, &|_| {}).unwrap();
                let there = |p: PathBuf| p.exists();
                for gone in [folder.join("regaliant.exe"), folder.join("upscalers/libxess.dll"), player.join("pcsettings.txt"), player.join("pcsettings.txt.bak"), cache.join("logs"), cache.join("shaders-old")] {
                    assert!(!there(gone.clone()), "{} is left", gone.display());
                }
                for stays in [folder.join("upscalers/nvngx_dlss.dll"), folder.join("notes.txt"), player.join("mine.txt"), player.join("game.zar"), cache.join("Add-ons/pack"), cache.join("runtime/game/eboot.bin"), docs.join("other.txt"), docs.join("saves/holiday.txt")] {
                    assert!(there(stays.clone()), "{} is gone", stays.display());
                }
                for saves in [player.join("saves/1/x"), player.join("save-backups/y"), player.join("PS5 Saves (imported 1)/z"), player.join("achievements.txt"), save, backup] {
                    assert_eq!(there(saves.clone()), !with_saves, "{}", saves.display());
                }
            }
        }
        std::fs::remove_dir_all(&root).unwrap();
    }
}
