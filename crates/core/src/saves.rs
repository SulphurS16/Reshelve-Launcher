//! Backups of a game's saves: the launcher's own, each one zip, and the ones the port makes. A restore
//! keeps what is there now as a backup first, and is done whole or not at all.
//!
//! The usual save folder is the port's own, and all of it counts. One the player chose may hold anything, such as
//! their documents or another game's saves. There only what the port's entry names is ever read, moved or
//! removed (`ours`).

use std::collections::BTreeMap;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use launcher_platform::{Places, plain};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

use crate::catalog::{Import, OwnBackups, Port, Saves, SavesSetting};
use crate::files::{below as files_in, beside};
use crate::install::Where;
use crate::package::belongs;
use crate::{noted, sfo};
use crate::swap::{remove_folder, rename};
use crate::version::Version;

/// What made a backup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    ByHand,
    BeforeUpdate,
    BeforeRestore,
    BeforeImport,
    /// The port itself, before a session changed a save.
    ByGame,
}

impl Why {
    const NAMES: [(Why, &'static str); 4] =
        [(Why::ByHand, "by-hand"), (Why::BeforeUpdate, "before-update"), (Why::BeforeRestore, "before-restore"), (Why::BeforeImport, "before-import")];

    fn name(self) -> &'static str {
        Why::NAMES.iter().find(|(w, _)| *w == self).map_or("", |(_, n)| n)
    }

    /// Out of what follows the time in a backup's name, such as `-before-import-2`.
    fn read(rest: &str) -> Why {
        Why::NAMES.iter().find(|(_, n)| rest.trim_start_matches('-').starts_with(n)).map_or(Why::ByGame, |(w, _)| *w)
    }
}

/// Where a backup's files are.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kept {
    Zip(PathBuf),
    /// Folders the port made, each with the save it is of, named from the save folder.
    Own(Vec<(PathBuf, String)>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Backup {
    /// When it was made, in seconds since 1970.
    pub at: i64,
    pub why: Why,
    pub bytes: u64,
    pub kept: Kept,
}

/// The launcher makes these by itself, so it also keeps them from piling up.
const KEPT: usize = 10;

pub fn folder(s: &Saves, at: &Where) -> PathBuf {
    at.saves.clone().unwrap_or_else(|| at.player.join(&s.folder))
}

/// The folder with the launcher's own backups of a port.
pub fn own_folder(places: &Places, id: &str) -> PathBuf {
    places.own_cache.join("backups").join(id)
}

/// Whether there is anything to back up.
pub fn any(s: &Saves, at: &Where) -> bool {
    !listed(s, at, &folder(s, at)).is_empty()
}

/// What of the port's there is in a folder, each a file or a folder named from there.
fn ours(s: &Saves, folder: &Path) -> Vec<String> {
    s.ours.iter().filter(|o| folder.join(o).exists() && !others(s, &folder.join(o))).cloned().collect()
}

/// Whether a save is another game's that has the same name. The two inFAMOUS games may share a folder.
fn others(s: &Saves, save: &Path) -> bool {
    let Some((i, [from, to])) = s.import.as_ref().and_then(|i| Some((i, i.begins?))) else { return false };
    let mut b = [0u8; 4];
    let read = File::open(save.join(&i.holds)).and_then(|mut f| io::Read::read_exact(&mut f, &mut b)).is_ok();
    // A damaged one doesn't say whose it is.
    let n = u32::from_le_bytes(b);
    read && n != 0 && !(from..=to).contains(&n)
}

/// The port's files in a save folder, by their names from there.
fn listed(s: &Saves, at: &Where, folder: &Path) -> Vec<(String, PathBuf)> {
    if at.saves.is_none() {
        return files_in(folder);
    }
    let of = |o: String| {
        let p = folder.join(&o);
        if p.is_file() { vec![(o, p)] } else { files_in(&p).into_iter().map(|(n, f)| (format!("{o}/{n}"), f)).collect() }
    };
    ours(s, folder).into_iter().flat_map(of).collect()
}

/// A time written `20261219-140500`, in UTC, as the ports write it too.
pub fn stamp(seconds: i64) -> String {
    jiff::Timestamp::from_second(seconds).map(|t| t.strftime("%Y%m%d-%H%M%S").to_string()).unwrap_or_default()
}

/// Reads such a time at the start of a name, and gives what comes after it.
fn read_stamp(name: &str) -> Option<(i64, &str)> {
    let (time, rest) = (name.get(..15)?, name.get(15..)?);
    let t = jiff::civil::DateTime::strptime("%Y%m%d-%H%M%S", time).ok()?.to_zoned_datetime(jiff::tz::TimeZone::UTC).ok()?;
    Some((t.timestamp().as_second(), rest))
}

/// The launcher's own backups in a folder.
fn zips(folder: &Path) -> Vec<Backup> {
    let all = std::fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|e| {
        let name = e.file_name().to_string_lossy().into_owned();
        let (at, rest) = name.strip_suffix(".zip").and_then(read_stamp)?;
        Some(Backup { at, why: Why::read(rest), bytes: e.metadata().map_or(0, |m| m.len()), kept: Kept::Zip(e.path()) })
    });
    all.collect()
}

/// Where the second copies of a port's backups are, in the folder the player chose for them.
pub fn copies(port: &Port, chosen: &Path) -> PathBuf {
    let name: String = port.game.chars().filter(|c| !r#"\/:*?"<>|"#.contains(*c)).collect();
    chosen.join(crate::branding::ID).join(name)
}

/// So many second copies are kept. They may be those of several PCs.
const COPIES: usize = 30;

/// Has a second copy of every backup of the launcher's in the folder the player chose.
pub fn copy(port: &Port, places: &Places, chosen: &Path) -> io::Result<()> {
    let to = copies(port, chosen);
    let own = zips(&own_folder(places, &port.id));
    if own.is_empty() {
        return Ok(());
    }
    std::fs::create_dir_all(&to)?;
    for b in own {
        let Kept::Zip(from) = b.kept else { continue };
        let to = to.join(from.file_name().unwrap_or_default());
        if to.metadata().is_ok_and(|m| m.len() == b.bytes) {
            continue;
        }
        let part = beside(&to, "new");
        std::fs::copy(&from, &part).and_then(|_| std::fs::rename(&part, &to)).inspect_err(|_| _ = std::fs::remove_file(&part))?;
    }
    let mut all = zips(&to);
    all.sort_by_key(|b| std::cmp::Reverse(b.at));
    for b in all.into_iter().skip(COPIES) {
        if let Kept::Zip(p) = b.kept {
            _ = std::fs::remove_file(p);
        }
    }
    Ok(())
}

/// All backups of a port's saves, the newest first. Those in the player's folder for second copies count too,
/// which may be from another PC.
pub fn list(port: &Port, places: &Places, at: &Where, chosen: Option<&Path>) -> Vec<Backup> {
    let Some(s) = &port.saves else { return Vec::new() };
    let mut all = zips(&own_folder(places, &port.id));
    if let Some(c) = chosen {
        let name = |b: &Backup| if let Kept::Zip(p) = &b.kept { p.file_name().map(|n| n.to_owned()) } else { None };
        let more: Vec<Backup> = zips(&copies(port, c)).into_iter().filter(|b| !all.iter().any(|o| name(o) == name(b))).collect();
        all.extend(more);
    }
    if let Some(o) = &s.own_backups {
        let saves = folder(s, at);
        // Beside each folder they ever were in, as far as that is known.
        let mut around = vec![at.player.clone()];
        if !o.at_home {
            let noted = port.keeps().and_then(|k| k.saves_setting.as_ref()).and_then(|w| w.noted.as_ref());
            let before = noted.map(|n| noted::before(n, &at.player, &at.player.join(&s.folder))).unwrap_or_default();
            around.extend(std::iter::once(&saves).chain(before.iter().map(|(_, f)| f)).filter_map(|f| f.parent().map(Path::to_path_buf)));
            around.sort_by_key(|f| plain(f));
            around.dedup_by_key(|f| plain(f));
        }
        all.extend(around.iter().flat_map(|root| ports_own(s, o, &saves, root)));
    }
    all.sort_by_key(|b| std::cmp::Reverse(b.at));
    all
}

/// The backups the port made. Those of one moment belong together.
fn ports_own(s: &Saves, o: &OwnBackups, saves: &Path, root: &Path) -> Vec<Backup> {
    type Named = BTreeMap<String, String>;
    fn walk(folder: &Path, parts: &[&str], named: &Named, found: &mut Vec<(String, PathBuf, Named)>) {
        let Some((part, rest)) = parts.split_first() else {
            found.push((named.get("stamp").cloned().unwrap_or_default(), folder.to_path_buf(), named.clone()));
            return;
        };
        let Some(word) = part.strip_prefix('{').and_then(|p| p.strip_suffix('}')) else { return walk(&folder.join(part), rest, named, found) };
        for e in std::fs::read_dir(folder).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
            let mut named = named.clone();
            named.insert(word.to_owned(), e.file_name().to_string_lossy().into_owned());
            walk(&e.path(), rest, &named, found);
        }
    }
    let mut found = Vec::new();
    walk(root, &o.at.split('/').collect::<Vec<_>>(), &Named::new(), &mut found);
    let mut by_time: BTreeMap<String, Backup> = BTreeMap::new();
    // A release's folder that a backup doesn't name is the one that is there.
    let title = title(s, saves);
    for (stamp, path, named) in found {
        let Some((at, rest)) = read_stamp(&stamp) else { continue };
        let of = named.iter().fold(o.of.clone(), |t, (k, v)| t.replace(&format!("{{{k}}}"), v)).replace("{title}", &title);
        let why = Why::read(rest);
        let b = by_time.entry(stamp).or_insert_with(|| Backup { at, why, bytes: 0, kept: Kept::Own(Vec::new()) });
        b.bytes += crate::files::size_of(&path);
        if let Kept::Own(all) = &mut b.kept {
            all.push((path, of));
        }
    }
    by_time.into_values().collect()
}

/// Makes a backup of everything there is of the saves. None when there is nothing.
pub fn back_up(port: &Port, places: &Places, at: &Where, why: Why) -> io::Result<Option<PathBuf>> {
    back_up_but(port, places, at, why, None)
}

/// The same, and one backup stays that would be too many otherwise.
fn back_up_but(port: &Port, places: &Places, at: &Where, why: Why, stays: Option<&Path>) -> io::Result<Option<PathBuf>> {
    let Some(s) = &port.saves else { return Ok(None) };
    let mut files: Vec<(String, PathBuf)> = listed(s, at, &folder(s, at)).into_iter().map(|(n, p)| (format!("saves/{n}"), p)).collect();
    if files.is_empty() {
        return Ok(None);
    }
    files.extend(s.also.iter().map(|f| (format!("player/{f}"), at.player.join(f))).filter(|(_, p)| p.is_file()));
    let to = own_folder(places, &port.id);
    std::fs::create_dir_all(&to)?;
    let now = jiff::Timestamp::now().as_second();
    // Two in one second are two backups all the same.
    let path = (now..).map(|t| to.join(format!("{}-{}.zip", stamp(t), why.name()))).find(|p| !p.exists()).unwrap_or_default();
    let part = beside(&path, "new");
    let write = || -> io::Result<()> {
        let mut z = ZipWriter::new(File::create(&part)?);
        for (name, from) in &files {
            z.start_file(name.as_str(), SimpleFileOptions::default()).map_err(io::Error::other)?;
            io::copy(&mut File::open(from)?, &mut z)?;
        }
        z.finish().map_err(io::Error::other)?.sync_all()?;
        std::fs::rename(&part, &path)
    };
    write().inspect_err(|_| _ = std::fs::remove_file(&part))?;
    log::info!("{} is backed up, {} files", port.port, files.len());
    if why != Why::ByHand {
        let old = list(port, places, at, None).into_iter().filter(|b| b.why == why).filter_map(|b| if let Kept::Zip(p) = b.kept { Some(p) } else { None });
        for p in old.skip(KEPT).filter(|p| Some(p.as_path()) != stays) {
            _ = std::fs::remove_file(p);
        }
    }
    Ok(Some(path))
}

/// Beside the save folder and never in it, where the game would take what is there for saves. A whole drive has
/// nothing beside it.
fn near(saves: &Path, word: &str) -> PathBuf {
    if saves.file_name().is_some() { beside(saves, word) } else { saves.join(format!(".{word}")) }
}

const NEW: &str = "launcher-new";
/// What was there, while something else takes its place. Only a restore that broke off leaves it behind.
const OLD: &str = "launcher-old";

/// Puts back what a restore moved aside if it broke off at that moment.
pub fn settle(port: &Port, at: &Where) {
    let Some(s) = &port.saves else { return };
    let saves = folder(s, at);
    let old = near(&saves, OLD);
    if !old.is_dir() {
        return;
    }
    let back = |from: &Path, to: &Path| {
        if !to.exists() {
            log::warn!("a restore that broke off is undone");
            _ = rename(from, to);
        }
    };
    if at.saves.is_none() {
        back(&old, &saves);
    } else {
        ours(s, &old).iter().for_each(|o| back(&old.join(o), &saves.join(o)));
    }
}

/// Lets go of what was moved aside, in two steps so that a rest of it is never taken for a restore that broke
/// off.
fn done_with(saves: &Path) {
    let (old, gone) = (near(saves, OLD), near(saves, "launcher-gone"));
    _ = remove_folder(&gone);
    if old.exists() {
        _ = rename(&old, &gone);
        _ = remove_folder(&gone);
    }
    _ = remove_folder(&near(saves, NEW));
}

/// Puts a backup back. Only the saves: achievements and settings stay as they are now, and come
/// from the backup only where there are none.
pub fn restore(port: &Port, places: &Places, at: &Where, b: &Backup) -> io::Result<()> {
    let s = port.saves.as_ref().ok_or(io::ErrorKind::NotFound)?;
    settle(port, at);
    let saves = folder(s, at);
    let (new, old) = (near(&saves, NEW), near(&saves, OLD));
    let chosen = if let Kept::Zip(p) = &b.kept { Some(p.as_path()) } else { None };
    back_up_but(port, places, at, Why::BeforeRestore, chosen)?;
    remove_folder(&new)?;
    let work = || match &b.kept {
        Kept::Zip(path) => {
            std::fs::create_dir_all(&new)?;
            let mut zip = ZipArchive::new(File::open(path)?).map_err(io::Error::other)?;
            for i in 0..zip.len() {
                let mut f = zip.by_index(i).map_err(io::Error::other)?;
                let name = f.name().map_err(io::Error::other)?.into_owned();
                let parts: Vec<&str> = name.split('/').collect();
                // Backups are the launcher's own, but a file on the disk may have been changed.
                if parts.len() < 2 || parts.iter().any(|p| p.is_empty() || *p == "." || *p == ".." || p.contains(['\\', ':'])) {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, format!("{name:?} is no name for a save")));
                }
                let inside: PathBuf = parts[1..].iter().collect();
                let to = match parts[0] {
                    "saves" => new.join(inside),
                    "player" if s.also.contains(&parts[1..].join("/")) && !at.player.join(&inside).exists() => at.player.join(inside),
                    _ => continue,
                };
                std::fs::create_dir_all(to.parent().unwrap_or(&new))?;
                io::copy(&mut f, &mut File::create(to)?)?;
            }
            // What was reached since isn't taken back.
            for (n, f) in listed(s, at, &saves).into_iter().filter(|(n, _)| belongs(&s.stays, n)) {
                std::fs::copy(f, new.join(n))?;
            }
            put(s, at, &new, &saves, &old)
        }
        Kept::Own(all) => {
            for (from, of) in all {
                let inside = |root: &Path| of.split('/').fold(root.to_path_buf(), |p, part| p.join(part));
                let (new, old) = (inside(&new), inside(&old));
                for (name, f) in files_in(from) {
                    let to = new.join(name);
                    std::fs::create_dir_all(to.parent().unwrap_or(&new))?;
                    std::fs::copy(f, to)?;
                }
                if new.is_dir() {
                    put_in_place(&new, &inside(&saves), &old)?;
                }
            }
            Ok(())
        }
    };
    work().inspect_err(|_| {
        // Everything is where it was. What couldn't be put back stays for the next try (`settle`).
        _ = remove_folder(&new);
        if files_in(&old).is_empty() {
            _ = remove_folder(&old);
        }
    })?;
    done_with(&saves);
    log::info!("a backup of {} from {} is back in place", port.port, stamp(b.at));
    Ok(())
}

/// Puts the saves in `new` in the place of those in the save folder, which are in `old` meanwhile. If any of it
/// fails, all of it is as it was.
fn put(s: &Saves, at: &Where, new: &Path, saves: &Path, old: &Path) -> io::Result<()> {
    if at.saves.is_none() {
        return put_in_place(new, saves, old);
    }
    remove_folder(old)?;
    let (here, come) = (ours(s, saves), ours(s, new));
    if let Some(n) = come.iter().find(|n| !here.contains(n) && saves.join(n).exists()) {
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, format!("{n} is another game's")));
    }
    let mut all: Vec<&String> = here.iter().chain(&come).collect();
    all.sort();
    all.dedup();
    let one = |n: &str| {
        if here.iter().any(|h| h == n) {
            rename(&saves.join(n), &old.join(n))?;
        }
        if come.iter().any(|c| c == n) { rename(&new.join(n), &saves.join(n)) } else { Ok(()) }
    };
    for (i, n) in all.iter().enumerate() {
        if let Err(e) = one(n) {
            for n in all[..=i].iter().rev() {
                if come.contains(n) && !new.join(n).exists() {
                    _ = rename(&saves.join(n), &new.join(n));
                }
                if old.join(n).exists() {
                    _ = rename(&old.join(n), &saves.join(n));
                }
            }
            return Err(e);
        }
    }
    Ok(())
}

/// Swaps a whole folder for another one, with the old one aside meanwhile. If that fails, it is back.
fn put_in_place(new: &Path, place: &Path, old: &Path) -> io::Result<()> {
    remove_folder(old)?;
    let had = place.exists();
    if had {
        rename(place, old)?;
    }
    rename(new, place).inspect_err(|_| {
        if had {
            _ = rename(old, place);
        }
    })
}

/// The release whose folder the saves are in, such as `CUSA03627`: the one saved last, or the usual one where
/// there is none yet.
fn title(s: &Saves, saves: &Path) -> String {
    let there = s.ours.iter().filter_map(|o| o.strip_prefix("1/")).filter(|t| saves.join("1").join(t).is_dir());
    let last = there.max_by_key(|t| newest(&files_in(&saves.join("1").join(t))));
    last.map(str::to_owned).or_else(|| s.import.as_ref()?.title.clone()).unwrap_or_default()
}

/// When the last of these files was written.
fn newest(files: &[(String, PathBuf)]) -> Option<std::time::SystemTime> {
    files.iter().filter_map(|(_, p)| p.metadata().and_then(|m| m.modified()).ok()).max()
}

/// What came of taking in saves from elsewhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    /// There were none.
    None,
    /// There were some, but they are still encrypted or another game's.
    Locked,
    /// Every place for them is taken.
    Full,
    /// So many wait for the port, which takes them in when it starts next.
    Waiting(usize),
    In(usize),
}

/// Takes in saves from a folder the player chose, the port's own way. Those that are there are backed up
/// first.
pub fn import(port: &Port, places: &Places, at: &Where, chosen: &Path) -> io::Result<Taken> {
    let Some((s, i)) = port.saves.as_ref().and_then(|s| Some((s, s.import.as_ref()?))) else { return Ok(Taken::None) };
    let mut locked = false;
    let found = saves_in(chosen, i, 6, &mut locked);
    if found.is_empty() {
        return Ok(if locked { Taken::Locked } else { Taken::None });
    }
    back_up(port, places, at, Why::BeforeImport)?;
    let saves = folder(s, at);
    let taken = if let Some(w) = &i.waits {
        let n = hand_over(at, &w.folder, &found)?;
        let file = port.settings.as_ref().map(|p| &p.file).ok_or(io::ErrorKind::NotFound)?;
        crate::pc_settings::put(port, &at.player.join(file), &[(w.key.as_str(), w.value.as_str())])?;
        Taken::Waiting(n)
    } else if let Some(to) = &i.to {
        let title = title(s, &saves);
        let mut names = Vec::new();
        for f in &found {
            let name = name_of(f, &i.saves);
            // The same save twice, such as a copy of it further down: the first one counts.
            if names.contains(&name) {
                continue;
            }
            let to = to.replace("{save}", &name).replace("{title}", &title).split('/').fold(saves.clone(), |p, part| p.join(part));
            put_save(f, &to, i)?;
            names.push(name);
            if i.alone {
                break;
            }
        }
        Taken::In(names.len())
    } else {
        let mut n = 0;
        for f in &found {
            let Some(free) = i.free.iter().map(|p| saves.join(p)).find(|p| !p.join(&i.holds).is_file()) else { break };
            put_save(f, &free, i)?;
            // The port reads what a save is called from here.
            let about = free.join("about.txt");
            if !about.is_file() {
                let said: Vec<String> = ["SUBTITLE", "DETAIL"].iter().filter_map(|k| sfo::of(f, k)).collect();
                let said = if said.is_empty() { name_of(f, &[]) } else { said.join("\n") };
                std::fs::write(about, format!("{said}\n"))?;
            }
            n += 1;
        }
        if n == 0 { Taken::Full } else { Taken::In(n) }
    };
    log::info!("{} took saves in, {taken:?}", port.port);
    Ok(taken)
}

/// Puts one save in its place, whole or not at all.
fn put_save(from: &Path, to: &Path, i: &Import) -> io::Result<()> {
    let (new, old) = (beside(to, "launcher-new"), beside(to, "launcher-old"));
    remove_folder(&new)?;
    if i.alone && to.is_dir() {
        // Everything the port keeps beside the one file stays, but for its copy of the save before.
        for (n, f) in files_in(to).into_iter().filter(|(n, _)| !n.starts_with(&i.holds)) {
            std::fs::create_dir_all(new.join(&n).parent().unwrap_or(&new))?;
            std::fs::copy(f, new.join(n))?;
        }
    }
    let files = files_in(from).into_iter().filter(|(n, _)| !i.alone || *n == i.holds);
    for (n, f) in files {
        std::fs::create_dir_all(new.join(&n).parent().unwrap_or(&new))?;
        std::fs::copy(f, new.join(n))?;
    }
    std::fs::create_dir_all(to.parent().unwrap_or(to))?;
    put_in_place(&new, to, &old)?;
    remove_folder(&old)
}

/// Lays saves into the folder the port takes them from.
fn hand_over(at: &Where, folder: &str, found: &[PathBuf]) -> io::Result<usize> {
    let to = at.player.join(folder);
    let new = beside(&to, "launcher-new");
    remove_folder(&new)?;
    let mut taken = Vec::new();
    for f in found {
        let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
        if taken.contains(&name) {
            continue;
        }
        for (n, from) in files_in(f) {
            let to = new.join(&name).join(n);
            std::fs::create_dir_all(to.parent().unwrap_or(&new))?;
            std::fs::copy(from, to)?;
        }
        taken.push(name);
    }
    // Something the player put there by hand and that still waits is kept beside it.
    if !files_in(&to).is_empty() {
        rename(&to, &at.player.join(format!("{folder} (before {})", stamp(jiff::Timestamp::now().as_second()))))?;
    }
    remove_folder(&to)?;
    rename(&new, &to)?;
    Ok(taken.len())
}

/// What a save's folder is called in the game: by its own word, else by its name, which save tools put the
/// release's number in front of.
fn name_of(folder: &Path, names: &[String]) -> String {
    let own = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let said = sfo::of(folder, "SAVEDATA_DIRECTORY").filter(|n| belongs(names, n) && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-'));
    said.unwrap_or_else(|| own.split_once('_').filter(|(t, _)| t.len() == 9 && t.starts_with("CUSA")).map_or(own.clone(), |(_, n)| n.to_owned()))
}

/// Whether a folder is a save the port can use. None: it isn't one at all.
fn is_save(folder: &Path, i: &Import) -> Option<bool> {
    let file = folder.join(&i.holds);
    let named = i.saves.is_empty() || folder.file_name().is_some_and(|n| belongs(&i.saves, &n.to_string_lossy())) || sfo::of(folder, "SAVEDATA_DIRECTORY").is_some_and(|n| belongs(&i.saves, &n));
    if !file.is_file() || !named {
        return None;
    }
    let long = i.long.is_none_or(|l| file.metadata().is_ok_and(|m| m.len() == l));
    let begins = i.begins.is_none_or(|[from, to]| {
        let mut b = [0u8; 4];
        File::open(&file).and_then(|mut f| io::Read::read_exact(&mut f, &mut b)).is_ok() && (from..=to).contains(&u32::from_le_bytes(b))
    });
    Some(long && begins)
}

fn saves_in(folder: &Path, i: &Import, deep: u32, locked: &mut bool) -> Vec<PathBuf> {
    match is_save(folder, i) {
        Some(true) => return vec![folder.to_path_buf()],
        Some(false) => {
            *locked = true;
            return Vec::new();
        }
        None => {}
    }
    let mut below: Vec<PathBuf> = std::fs::read_dir(folder).into_iter().flatten().flatten().take(3000).filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect();
    below.sort();
    if deep == 0 { Vec::new() } else { below.iter().flat_map(|f| saves_in(f, i, deep - 1, locked)).collect() }
}

/// Removes a port's saves from a folder the player chose, with the port's backups beside them, and nothing else
/// that is in it.
pub fn remove(port: &Port, at: &Where) {
    let Some(s) = &port.saves else { return };
    let saves = folder(s, at);
    let mut all: Vec<PathBuf> = ours(s, &saves).iter().map(|o| saves.join(o)).collect();
    // What is empty after it goes as well, where it isn't a folder of the player's.
    let mut folders = vec![saves.join("1")];
    if let (Some(o), Some(around)) = (s.own_backups.as_ref().filter(|o| !o.at_home), saves.parent()) {
        let named = |p: &Path, i: &Import| p.strip_prefix(around).is_ok_and(|p| p.components().any(|c| belongs(&i.saves, &c.as_os_str().to_string_lossy())));
        let theirs = |p: &Path| s.import.as_ref().is_none_or(|i| i.saves.is_empty() || named(p, i));
        for (p, _) in ports_own(s, o, &saves, around).into_iter().filter_map(|b| if let Kept::Own(k) = b.kept { Some(k) } else { None }).flatten().filter(|(p, _)| theirs(p)) {
            folders.extend(p.ancestors().skip(1).take_while(|a| *a != around).map(Path::to_path_buf));
            all.push(p);
        }
    }
    let own = port.keeps().and_then(|k| k.saves_setting.as_ref()).map(|w| w.own.as_str());
    folders.extend(saves.ancestors().take(2).filter(|f| named(f, &s.folder) || own.is_some_and(|o| named(f, o))).map(Path::to_path_buf));
    for p in all {
        let gone = if p.is_dir() { remove_folder(&p) } else { crate::swap::remove_file(&p) };
        if let Err(e) = gone {
            log::warn!("a save can't be removed: {e}");
        }
    }
    folders.sort_by_key(|f| std::cmp::Reverse(f.components().count()));
    for f in folders {
        _ = std::fs::remove_dir(f);
    }
}

fn named(f: &Path, n: &str) -> bool {
    f.file_name().is_some_and(|f| f.eq_ignore_ascii_case(n))
}

/// The folder the saves get when the player chooses one, and what the port's setting says then. It is one of their own
/// in there, so they never lie among other things, unless the folder is theirs already, by its name or by what is in
/// it.
fn place(s: &Saves, w: &SavesSetting, chosen: &Path) -> (PathBuf, String) {
    let holds = |f: &Path| !ours(s, f).is_empty();
    let inside = |f: &Path| w.within(&f.to_string_lossy());
    let around = if named(chosen, &w.own) { chosen.to_path_buf() } else { chosen.join(&w.own) };
    if let Some(n) = &w.noted {
        // Any folder can be the saves' own there, and one in them means them.
        let near = [chosen.to_path_buf(), inside(chosen), inside(&around), around.clone()];
        let above = || chosen.ancestors().skip(1).take(3).find(|f| ours(s, f).iter().any(|o| plain(chosen).starts_with(plain(&f.join(o))) || plain(&f.join(o)).starts_with(plain(chosen))));
        let found = near.into_iter().find(|f| holds(f)).or_else(|| above().map(Path::to_path_buf));
        return (found.unwrap_or_else(|| inside(&around)), n.word.clone());
    }
    let theirs = if holds(&inside(chosen)) {
        chosen.to_path_buf()
    } else {
        // The very folder with the saves, where that is one the port makes in the folder it is told.
        chosen.parent().filter(|up| holds(chosen) && plain(&inside(up)) == plain(chosen)).map_or(around, Path::to_path_buf)
    };
    (inside(&theirs), theirs.to_string_lossy().into_owned())
}

/// The folder the saves are in, if that is one of the player's own which the port in this version doesn't know of.
pub fn unknown_to(port: &Port, at: &Where, version: &Version) -> Option<PathBuf> {
    let setting = |p: &Port| p.keeps().and_then(|k| k.saves_setting.clone());
    let w = setting(port).filter(|_| setting(&port.as_of(version)).is_none())?;
    let n = w.noted.as_ref()?;
    at.saves.clone().filter(|_| crate::pc_settings::one(port, &at.player, &w.key).is_some_and(|v| v == n.word))
}

/// Whether a folder is no place for saves: the port's own ones, which come and go with it, and a game's, which nobody
/// changes.
fn no_place(at: &Where, port_folder: &Path, to: &Path) -> bool {
    let to_plain = plain(to);
    let ports = [&at.player, &at.cache, port_folder].into_iter().any(|f| to_plain.starts_with(plain(f)));
    ports || to.ancestors().any(|f| f.join("eboot.bin").is_file() || f.join("sce_sys").is_dir())
}

/// Keeps the saves in another folder from now on, or in the usual one again. Those there are go along, and also
/// stay where they were. Where that folder has some already, the ones played last count, and the others are in a
/// backup. Only once all of that is done the port is told, so whatever goes wrong before leaves everything as it was.
pub fn move_to(port: &Port, places: &Places, at: &Where, port_folder: &Path, chosen: Option<&Path>) -> io::Result<()> {
    let (s, w) = port.saves.as_ref().zip(port.keeps().and_then(|k| k.saves_setting.as_ref())).ok_or(io::ErrorKind::NotFound)?;
    let usual = at.player.join(&s.folder);
    let chosen = chosen.map(|p| place(s, w, p)).filter(|(p, _)| plain(p) != plain(&usual));
    if chosen.as_ref().is_some_and(|(p, _)| no_place(at, port_folder, p)) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let file = at.player.join(port.settings.as_ref().map(|p| &p.file).ok_or(io::ErrorKind::NotFound)?);
    let now = Where { saves: chosen.as_ref().map(|(p, _)| p.clone()), ..at.clone() };
    let (from, to) = (folder(s, at), folder(s, &now));
    let undo = match (&w.noted, &now.saves) {
        (Some(n), Some(to)) => Some(noted::choose(n, &at.player, to)?),
        _ => None,
    };
    let along = bring(port, places, s, at, &now).inspect_err(|_| {
        _ = remove_folder(&near(&to, NEW));
        if let Some(undo) = undo {
            undo();
        }
    })?;
    if w.noted.is_some() {
        noted::moved(port, at, &from, &to, along)?;
    }
    let value = chosen.map_or_else(|| w.usual.clone(), |(_, v)| v);
    crate::pc_settings::put(port, &file, &[(w.key.as_str(), value.as_str())])
}

/// Has the saves in the folder of `now` too, unless it has some already that were played later. Whether they went there.
fn bring(port: &Port, places: &Places, s: &Saves, at: &Where, now: &Where) -> io::Result<bool> {
    let (from, to) = (folder(s, at), folder(s, now));
    std::fs::create_dir_all(&to)?;
    let (have, there) = (listed(s, at, &from), listed(s, now, &to));
    if plain(&to) == plain(&from) || have.is_empty() || !there.is_empty() && newest(&there) >= newest(&have) {
        return Ok(false);
    }
    if !there.is_empty() {
        back_up(port, places, now, Why::BeforeImport)?;
    }
    let new = near(&to, NEW);
    remove_folder(&new)?;
    for (n, f) in have {
        let to = new.join(n);
        std::fs::create_dir_all(to.parent().unwrap_or(&new))?;
        std::fs::copy(f, to)?;
    }
    put(s, now, &new, &to, &near(&to, OLD))?;
    done_with(&to);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(root: &Path, files: &[(&str, &str)]) {
        for (n, t) in files {
            std::fs::create_dir_all(root.join(n).parent().unwrap()).unwrap();
            std::fs::write(root.join(n), t).unwrap();
        }
    }

    #[test]
    fn a_save_comes_back_as_it_was() {
        let root = std::env::temp_dir().join(format!("launcher-saves-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&root);
        let places = Places::test("Name", &root);
        let port = crate::catalog::load().into_iter().find(|p| p.id == "regaliant").unwrap();
        let player = places.roaming.join("Regaliant");
        let at = Where { player: player.clone(), cache: places.local.join("Regaliant"), logs: None, saves: None };
        assert!(back_up(&port, &places, &at, Why::ByHand).unwrap().is_none());
        let one = "saves/1/PPSA01341/SAVEDATA0PlayerProfile0";
        let other = "saves/1/PPSA01341/SAVEDATA0OptionsProfile0/USR-DATA";
        put(&player, &[(&format!("{one}/USR-DATA"), "first"), (&format!("{one}/sce_sys/param.bin"), "p"), (other, "options"), ("achievements.txt", "trophy 1 5"), ("pcsettings.txt", "a = 1")]);
        back_up(&port, &places, &at, Why::ByHand).unwrap().unwrap();
        back_up(&port, &places, &at, Why::ByHand).unwrap().unwrap();
        assert_eq!(list(&port, &places, &at, None).len(), 2);

        // Played on since: a newer save, a file that wasn't there, one more achievement, no settings.
        put(&player, &[(&format!("{one}/USR-DATA"), "second"), (&format!("{one}/new"), "x"), ("achievements.txt", "trophy 1 5\ntrophy 2 9")]);
        std::fs::remove_file(player.join("pcsettings.txt")).unwrap();
        let b = list(&port, &places, &at, None).into_iter().find(|b| b.why == Why::ByHand).unwrap();
        restore(&port, &places, &at, &b).unwrap();
        let read = |n: &str| std::fs::read_to_string(player.join(n)).unwrap_or_default();
        assert_eq!((read(&format!("{one}/USR-DATA")).as_str(), read(other).as_str()), ("first", "options"));
        assert!(!player.join(one).join("new").exists());
        assert!(read("achievements.txt").contains("trophy 2") && read("pcsettings.txt") == "a = 1");
        // And what was there before the restore is a backup too.
        let b = list(&port, &places, &at, None).into_iter().find(|b| b.why == Why::BeforeRestore).unwrap();
        restore(&port, &places, &at, &b).unwrap();
        assert_eq!(read(&format!("{one}/USR-DATA")), "second");

        // The port's own, two saves of one moment in one line.
        let own = "save-backups/1/PPSA01341";
        put(&player, &[(&format!("{own}/SAVEDATA0PlayerProfile0/20261216-080132/USR-DATA"), "older"), (&format!("{own}/SAVEDATA0OptionsProfile0/20261216-080132/USR-DATA"), "older options"), (&format!("{own}/SAVEDATA0PlayerProfile0/20261210-080132-before-import/USR-DATA"), "oldest"), (&format!("{own}/SAVEDATA0PlayerProfile0/nonsense/USR-DATA"), "")]);
        let all = list(&port, &places, &at, None);
        let b = all.iter().find(|b| b.why == Why::ByGame).unwrap();
        assert_eq!((b.at, matches!(&b.kept, Kept::Own(v) if v.len() == 2)), (1_797_408_092, true));
        assert!(all.iter().any(|b| b.why == Why::BeforeImport && matches!(b.kept, Kept::Own(_))));
        restore(&port, &places, &at, b).unwrap();
        assert_eq!((read(&format!("{one}/USR-DATA")).as_str(), read(other).as_str()), ("older", "older options"));
        assert!(!player.join(one).join("sce_sys").exists());
        assert!(std::fs::read_dir(&player).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().contains("launcher-")));

        // Saves from elsewhere, handed to the port its own way.
        put(&root, &[("stick/PS5/PPSA01342/SAVEDATA0PlayerProfile0/USR-DATA", "from a console"), ("stick/other/notes.txt", "")]);
        assert_eq!(import(&port, &places, &at, &root.join("stick/other")).unwrap(), Taken::None);
        put(&player, &[("PS5 Saves/mine/USR-DATA", "waiting")]);
        assert_eq!(import(&port, &places, &at, &root.join("stick")).unwrap(), Taken::Waiting(1));
        let kept = std::fs::read_dir(&player).unwrap().flatten().find(|e| e.file_name().to_string_lossy().starts_with("PS5 Saves (before ")).unwrap();
        assert_eq!(std::fs::read_to_string(kept.path().join("mine/USR-DATA")).unwrap(), "waiting");
        // A restore that broke off between its two steps.
        std::fs::rename(player.join("saves"), player.join("saves.launcher-old")).unwrap();
        settle(&port, &at);
        assert_eq!(read(&format!("{one}/USR-DATA")), "older");
        assert_eq!(read("PS5 Saves/SAVEDATA0PlayerProfile0/USR-DATA"), "from a console");
        assert!(read("pcsettings.txt").contains("Setting_PC_ImportSaves = 1"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The other four ports, each with its own way of keeping saves.
    #[test]
    fn saves_from_elsewhere_get_their_places() {
        let root = std::env::temp_dir().join(format!("launcher-imports-{}", std::process::id()));
        for (id, name, file, bytes, wanted) in [
            ("sotc", "CUSA08809_SAVEDATA0ShadowProgress0", "USR-DATA", vec![1; 20], "1/CUSA08809/SAVEDATA0ShadowProgress0/USR-DATA"),
            ("iss", "infamousssAuto0", "dis.dat", vec![0x7b, 0, 0, 0, 9], "infamousssUser0/dis.dat"),
            ("ifl", "infamousssAuto0", "dis.dat", vec![0x8a, 0, 0, 0, 9], "infamousssUser0/dis.dat"),
            ("tlg", "CUSA03745", "memory.dat", [vec![0xf8, 0xff, 0x0f, 0], vec![0; (1 << 20) - 4]].concat(), "1/CUSA03627/sdmemory/memory.dat"),
        ] {
            _ = std::fs::remove_dir_all(&root);
            let places = Places::test("Name", &root);
            let port = crate::catalog::load().into_iter().find(|p| p.id == id).unwrap();
            let home = places.home.join("port");
            let at = crate::install::places_of(&port, &places, &home).unwrap();
            let stick = root.join("stick").join(name);
            std::fs::create_dir_all(&stick).unwrap();
            std::fs::write(stick.join(file), &bytes).unwrap();
            assert_eq!(import(&port, &places, &at, &root.join("stick")).unwrap(), Taken::In(1), "{id}");
            let saves = folder(port.saves.as_ref().unwrap(), &at);
            assert_eq!(std::fs::read(saves.join(wanted)).unwrap(), bytes, "{id}");
            assert!(files_in(&saves).iter().all(|(n, _)| !n.contains("launcher-")), "{id}");
            // One that isn't unlocked is told apart from none at all.
            if id != "sotc" {
                std::fs::write(stick.join(file), b"sealed").unwrap();
                assert_eq!(import(&port, &places, &at, &root.join("stick")).unwrap(), Taken::Locked, "{id}");
            }
            // Another folder for them, with those there are.
            move_to(&port, &places, &at, &home, Some(&root.join("drive"))).unwrap();
            let now = crate::install::places_of(&port, &places, &home).unwrap();
            let new = folder(port.saves.as_ref().unwrap(), &now);
            assert!(new.starts_with(root.join("drive")) && new.join(wanted).is_file() && saves.join(wanted).is_file(), "{id}: {}", new.display());
            std::fs::write(root.join("drive/mine.txt"), "").unwrap();
            remove(&port, &now);
            assert!(!new.join(wanted).exists() && root.join("drive/mine.txt").is_file(), "{id}");
            move_to(&port, &places, &now, &home, None).unwrap();
            assert_eq!(crate::install::places_of(&port, &places, &home).unwrap().saves, None, "{id}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    fn port(id: &str) -> Port {
        crate::catalog::load().into_iter().find(|p| p.id == id).unwrap()
    }

    /// The port has the setting itself name one of the player's folders, with other things in it.
    fn chosen(port: &Port, places: &Places, home: &Path, to: &Path) -> Where {
        let at = crate::install::places_of(port, places, home).unwrap();
        let (file, key) = (at.player.join(&port.settings.as_ref().unwrap().file), &port.keeps().unwrap().saves_setting.as_ref().unwrap().key);
        crate::pc_settings::put(port, &file, &[(key.as_str(), &to.to_string_lossy())]).unwrap();
        crate::install::places_of(port, places, home).unwrap()
    }

    #[test]
    fn nothing_else_in_a_chosen_folder_is_touched() {
        let root = std::env::temp_dir().join(format!("launcher-chosen-{}", std::process::id()));
        let number = |n: u8, more: &str| [vec![n, 0, 0, 0], more.as_bytes().to_vec()].concat();
        for (id, inside, save, kind) in
            [("sotc", "saves/", "1/CUSA08809/SAVEDATA0ShadowProgress0/USR-DATA", 1), ("tlg", "", "1/CUSA03627/sdmemory/memory.dat", 1), ("iss", "", "infamousssUser0/dis.dat", 0x7b), ("ifl", "", "infamousssUser0/dis.dat", 0x8a)]
        {
            _ = std::fs::remove_dir_all(&root);
            let (places, port, mine) = (Places::test("Name", &root), port(id), root.join("Dropbox"));
            let at = chosen(&port, &places, &places.home.join("port"), &mine);
            let saves = folder(port.saves.as_ref().unwrap(), &at);
            assert_eq!(saves, mine.join(inside), "{id}");
            // Another game's saves, one of them with the same name, and what else may be in a cloud folder.
            let other = number(if kind == 0x7b { 0x8a } else { 0x7b }, "other");
            put(&saves, &[("notes.txt", "mine"), ("1/CUSA00900/SAVE/x", "another game"), ("another/deep/x", "y")]);
            put(&mine, &[("Screenshots/a.png", "a"), ("save-backups/mine/x", "b"), ("save-backups/20261216-080132/x/y", "c")]);
            std::fs::create_dir_all(saves.join("infamousssUser3")).unwrap();
            std::fs::write(saves.join("infamousssUser3/dis.dat"), &other).unwrap();
            let before = files_in(&mine);
            let write = |t: &str| {
                std::fs::create_dir_all(saves.join(save).parent().unwrap()).unwrap();
                std::fs::write(saves.join(save), number(kind, t)).unwrap();
            };
            let read = || std::fs::read(saves.join(save)).unwrap_or_default();
            write("first");
            let zip = back_up(&port, &places, &at, Why::ByHand).unwrap().unwrap();
            let mut names = Vec::new();
            let mut z = ZipArchive::new(File::open(&zip).unwrap()).unwrap();
            for i in 0..z.len() {
                names.push(z.by_index(i).unwrap().name().unwrap().into_owned());
            }
            assert_eq!(names.iter().filter(|n| n.starts_with("saves/")).collect::<Vec<_>>(), [&format!("saves/{save}")], "{id}");
            write("second");
            put(&mine, &[("later.txt", "since then")]);
            let b = list(&port, &places, &at, None).into_iter().find(|b| b.why == Why::ByHand).unwrap();
            restore(&port, &places, &at, &b).unwrap();
            assert_eq!(read(), number(kind, "first"), "{id}");
            // A save of another game in the place of one that comes back stays, and so does everything.
            std::fs::write(saves.join(save), &other).unwrap();
            if kind != 1 {
                assert!(restore(&port, &places, &at, &b).is_err());
                assert_eq!(read(), other, "{id}");
            }
            write("third");
            // The port's own backups beside its saves go with them.
            if id == "sotc" {
                put(&mine, &[("save-backups/20261216-080132/SAVEDATA0ShadowProgress0/USR-DATA", "own")]);
            }
            remove(&port, &at);
            assert!(!saves.join(save).exists(), "{id}");
            assert!(std::fs::read_to_string(mine.join("later.txt")).is_ok());
            std::fs::remove_file(mine.join("later.txt")).unwrap();
            assert_eq!(files_in(&mine), before, "{id}");
            assert_eq!(std::fs::read_dir(&root).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains("launcher-")).count(), 0, "{id}");
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_saves_played_last_go_along() {
        let root = std::env::temp_dir().join(format!("launcher-moved-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&root);
        let (places, port) = (Places::test("Name", &root), port("tlg"));
        let (home, s) = (places.home.join("port"), port.saves.clone().unwrap());
        let now = || crate::install::places_of(&port, &places, &home).unwrap();
        let file = |at: &Where| folder(&s, at).join("1/CUSA03627/sdmemory/memory.dat");
        let write = |at: &Where, t: &str, hours: u64| {
            put(file(at).parent().unwrap(), &[("memory.dat", t)]);
            let when = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_790_000_000 + hours * 3600);
            File::options().write(true).open(file(at)).unwrap().set_modified(when).unwrap();
        };
        let read = |at: &Where| std::fs::read_to_string(file(at)).unwrap_or_default();
        let usual = now();
        write(&usual, "at first", 1);
        // Into the player's documents, where they get a folder of their own.
        put(&root.join("docs"), &[("letter.txt", "mine")]);
        move_to(&port, &places, &usual, &home, Some(&root.join("docs"))).unwrap();
        let docs = now();
        assert_eq!((folder(&s, &docs), read(&docs).as_str(), read(&usual).as_str()), (root.join("docs/The Last Guardian"), "at first", "at first"));
        // A month later back to the usual place: what was played goes along, and what was there is in a backup.
        write(&docs, "a month later", 700);
        move_to(&port, &places, &docs, &home, None).unwrap();
        assert_eq!((now().saves, read(&usual).as_str(), read(&docs).as_str()), (None, "a month later", "a month later"));
        let b = list(&port, &places, &usual, None).into_iter().find(|b| b.why == Why::BeforeImport).unwrap();
        restore(&port, &places, &usual, &b).unwrap();
        assert_eq!(read(&usual), "at first");
        // Newer ones that are there, such as from another PC, stay. (What was put back a moment ago would be newer.)
        write(&usual, "at first", 1);
        write(&docs, "from the laptop", 900);
        move_to(&port, &places, &usual, &home, Some(&root.join("docs"))).unwrap();
        assert_eq!((now().saves, read(&docs).as_str()), (docs.saves.clone(), "from the laptop"));
        // Not into the port's own folders.
        assert_eq!(move_to(&port, &places, &docs, &home, Some(&usual.player.join("logs"))).unwrap_err().kind(), io::ErrorKind::InvalidInput);
        assert_eq!(now().saves, docs.saves);
        assert_eq!(std::fs::read_to_string(root.join("docs/letter.txt")).unwrap(), "mine");
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Regaliant's own way, whose files the port has to understand. What it says of them was seen with its program.
    #[test]
    fn a_noted_folder_is_known_to_the_port() {
        let root = std::env::temp_dir().join(format!("launcher-noted-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&root);
        let (places, now) = (Places::test("Name", &root), port("regaliant").as_of(&"0.3.4".parse().unwrap()));
        let (home, s) = (places.home.join("port"), now.saves.clone().unwrap());
        let at = || crate::install::places_of(&now, &places, &home).unwrap();
        let player = at().player;
        let read = |p: PathBuf| std::fs::read_to_string(p).unwrap_or_default();
        let said = |n: &str| read(player.join(n));
        let save = "1/PPSA01341/SAVEDATA0PlayerProfile0/USR-DATA";
        let write = |folder: &Path, text: &str, hours: u64| {
            put(folder, &[(save, text)]);
            let when = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_790_000_000 + hours * 3600);
            File::options().write(true).open(folder.join(save)).unwrap().set_modified(when).unwrap();
        };
        let usual = player.join("saves");
        write(&usual, "one", 1);
        put(&player, &[("save-backups/1/PPSA01341/SAVEDATA0PlayerProfile0/20261216-080132/USR-DATA", "kept")]);
        // To another drive, where they get a folder of their own.
        let drive = root.join("drive");
        move_to(&now, &places, &at(), &home, Some(&drive)).unwrap();
        let there = drive.join("Demon's Souls").join("saves");
        assert_eq!((at().saves, read(there.join(save)).as_str(), read(usual.join(save)).as_str()), (Some(there.clone()), "one", "one"));
        assert!(said("pcsettings.txt").contains("Setting_PC_SaveFolder = 3"));
        assert_eq!((said("own-save-folder.txt"), said("save-folder.txt")), (format!("{}\n", there.display()), format!("{}\n", there.display())));
        let left = said("save-folders.txt");
        let (what, before) = left.trim_end().split_once('\t').unwrap();
        assert_eq!((what.len(), before), (64, usual.to_string_lossy().as_ref()));
        // The port's backups are found where they were made.
        assert!(list(&now, &places, &at(), None).iter().any(|b| b.why == Why::ByGame));
        // Played on there and back again. The port goes on with the newer ones, and knows the others for what it left.
        write(&there, "two", 9);
        move_to(&now, &places, &at(), &home, None).unwrap();
        assert_eq!((at().saves, read(usual.join(save)).as_str()), (None, "two"));
        assert!(said("pcsettings.txt").contains("Setting_PC_SaveFolder = 0") && said("save-folders.txt").lines().all(|l| l.split('\t').next().unwrap().len() == 64));
        // Somebody points into a folder that holds such saves already, or at the very folder of a save.
        write(&root.join("cloud/old saves"), "from the laptop", 30);
        for chosen in ["cloud/old saves", "cloud/old saves/1/PPSA01341", "cloud/old saves/1/PPSA01341/SAVEDATA0PlayerProfile0"] {
            move_to(&now, &places, &at(), &home, Some(&root.join(chosen))).unwrap();
            assert_eq!((at().saves, read(root.join("cloud/old saves").join(save)).as_str()), (Some(root.join("cloud/old saves")), "from the laptop"), "{chosen}");
        }
        // Those weren't the ones of before, so nothing left behind is an older state of them.
        assert!(said("save-folders.txt").lines().all(|l| l.starts_with('\t')), "{}", said("save-folders.txt"));
        // A version that only knows the setting's own three folders can't have them there.
        let old = |v: &str| unknown_to(&now, &at(), &v.parse().unwrap());
        assert_eq!((old("0.3.2"), old("0.3.3")), (Some(root.join("cloud/old saves")), None));
        // Not into a game, the port or its things.
        put(&root.join("game"), &[("eboot.bin", "x")]);
        for bad in [root.join("game/saves here"), home.join("x"), player.join("logs")] {
            assert_eq!(move_to(&now, &places, &at(), &home, Some(&bad)).unwrap_err().kind(), io::ErrorKind::InvalidInput);
            assert!(!root.join("game/saves here").exists());
        }
        // A portable copy that was moved has its saves with it, whatever its note says.
        put(&home, &[("portable.txt", ""), ("user/save-folder.txt", r"D:\before\user\saves"), ("user/saves/x", "")]);
        assert_eq!(at().saves, None);
        // An uninstall takes the saves and nothing else.
        put(&drive, &[("Demon's Souls/mine.txt", "mine"), ("Demon's Souls/saves/holiday.txt", "mine")]);
        write(&there, "x", 1);
        remove(&now, &Where { saves: Some(there.clone()), ..at() });
        assert!(!there.join("1").exists() && there.join("holiday.txt").is_file() && drive.join("Demon's Souls/mine.txt").is_file());
        assert_eq!(folder(&s, &at()), at().player.join("saves"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_restore_takes_back_the_saves_alone() {
        let root = std::env::temp_dir().join(format!("launcher-alone-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&root);
        let places = Places::test("Name", &root);
        let sotc = port("sotc");
        let at = crate::install::places_of(&sotc, &places, &places.home.join("port")).unwrap();
        let saves = folder(sotc.saves.as_ref().unwrap(), &at);
        put(&saves, &[("1/CUSA08809/SAVEDATA0ShadowProgress0/USR-DATA", "first"), ("trophies-CUSA08809.txt", "1 5"), ("1/\u{65e5}\u{672c}\u{8a9e}/x", "a folder of nine bytes")]);
        for _ in 0..KEPT {
            back_up(&sotc, &places, &at, Why::BeforeRestore).unwrap().unwrap();
        }
        put(&saves, &[("1/CUSA08809/SAVEDATA0ShadowProgress0/USR-DATA", "second"), ("trophies-CUSA08809.txt", "1 5\n2 9")]);
        // The oldest one, which would be one too many as soon as the next is made.
        let oldest = list(&sotc, &places, &at, None).into_iter().rfind(|b| b.why == Why::BeforeRestore).unwrap();
        restore(&sotc, &places, &at, &oldest).unwrap();
        let read = |n: &str| std::fs::read_to_string(saves.join(n)).unwrap_or_default();
        assert_eq!((read("1/CUSA08809/SAVEDATA0ShadowProgress0/USR-DATA").as_str(), read("trophies-CUSA08809.txt").as_str()), ("first", "1 5\n2 9"));
        assert!(matches!(&oldest.kept, Kept::Zip(p) if p.is_file()));

        // The port's own backup finds its way where there are no saves any more.
        let tlg = port("tlg");
        let at = crate::install::places_of(&tlg, &places, &places.home.join("port")).unwrap();
        put(&at.player, &[("save-backups/20261216-080132/sdmemory/memory.dat", "kept")]);
        let b = list(&tlg, &places, &at, None).remove(0);
        restore(&tlg, &places, &at, &b).unwrap();
        assert_eq!(std::fs::read_to_string(at.player.join("saves/1/CUSA03627/sdmemory/memory.dat")).unwrap(), "kept");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn times_are_written_as_the_ports_write_them() {
        assert_eq!(stamp(1_797_408_092), "20261216-080132");
        assert_eq!(read_stamp("20261216-080132-before-import"), Some((1_797_408_092, "-before-import")));
        assert_eq!(read_stamp("2026-12-16"), None);
        assert_eq!(read_stamp("20261316-080132"), None);
    }

    #[test]
    fn backups_have_a_second_copy() {
        let root = std::env::temp_dir().join(format!("launcher-copies-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&root);
        let places = Places::test("Name", &root);
        let port = crate::catalog::load().into_iter().find(|p| p.id == "regaliant").unwrap();
        let player = places.roaming.join("Regaliant");
        let at = Where { player: player.clone(), cache: places.local.join("Regaliant"), logs: None, saves: None };
        let cloud = root.join("cloud");
        put(&player, &[("saves/1/x/USR-DATA", "one")]);
        copy(&port, &places, &cloud).unwrap();
        assert!(!cloud.exists());
        back_up(&port, &places, &at, Why::ByHand).unwrap().unwrap();
        copy(&port, &places, &cloud).unwrap();
        let there = |p: &Path| std::fs::read_dir(p).into_iter().flatten().count();
        assert_eq!((there(&copies(&port, &cloud)), list(&port, &places, &at, Some(&cloud)).len()), (1, 1));
        // On another PC, where there are only the copies.
        std::fs::remove_dir_all(own_folder(&places, &port.id)).unwrap();
        std::fs::write(player.join("saves/1/x/USR-DATA"), "two").unwrap();
        let all = list(&port, &places, &at, Some(&cloud));
        assert_eq!((all.len(), list(&port, &places, &at, None).len()), (1, 0));
        restore(&port, &places, &at, &all[0]).unwrap();
        assert_eq!(std::fs::read_to_string(player.join("saves/1/x/USR-DATA")).unwrap(), "one");
        std::fs::remove_dir_all(&root).unwrap();
    }
}
