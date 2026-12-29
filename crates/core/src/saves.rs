//! Backups of a game's saves: the launcher's own, each one zip, and the ones the port makes. A restore
//! keeps what is there now as a backup first, and puts the whole save folder in place in one step.

use std::collections::BTreeMap;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use launcher_platform::Places;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

use crate::catalog::{Import, OwnBackups, Port, Saves};
use crate::files::beside;
use crate::install::Where;
use crate::package::belongs;
use crate::sfo;
use crate::swap::{remove_folder, rename};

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
    !files_in(&folder(s, at)).is_empty()
}

/// Every file in a folder and the folders in it, by its name from there with `/` between folders.
fn files_in(folder: &Path) -> Vec<(String, PathBuf)> {
    fn walk(folder: &Path, name: &str, deep: u32, all: &mut Vec<(String, PathBuf)>) {
        for e in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let name = format!("{name}{}", e.file_name().to_string_lossy());
            match e.file_type() {
                Ok(t) if t.is_dir() && deep > 0 => walk(&e.path(), &format!("{name}/"), deep - 1, all),
                Ok(t) if t.is_file() => all.push((name, e.path())),
                _ => {}
            }
        }
    }
    let mut all = Vec::new();
    walk(folder, "", 12, &mut all);
    all.sort();
    all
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
    chosen.join(crate::branding::NAME).join(name)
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
        all.extend(ports_own(o, &saves, if o.at_home { &at.player } else { saves.parent().unwrap_or(&at.player) }));
    }
    all.sort_by_key(|b| std::cmp::Reverse(b.at));
    all
}

/// The backups the port made. Those of one moment belong together.
fn ports_own(o: &OwnBackups, saves: &Path, root: &Path) -> Vec<Backup> {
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
    for (stamp, path, named) in found {
        let Some((at, rest)) = read_stamp(&stamp) else { continue };
        // A release's folder that the backup doesn't name is the one that is there.
        let title = titles(saves).first().cloned().unwrap_or_default();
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
    let Some(s) = &port.saves else { return Ok(None) };
    let mut files: Vec<(String, PathBuf)> = files_in(&folder(s, at)).into_iter().map(|(n, p)| (format!("saves/{n}"), p)).collect();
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
        for p in old.skip(KEPT) {
            _ = std::fs::remove_file(p);
        }
    }
    Ok(Some(path))
}

/// Puts the save folder back if a restore broke off at the one moment it isn't there.
pub fn settle(port: &Port, at: &Where) {
    let Some(saves) = port.saves.as_ref().map(|s| folder(s, at)) else { return };
    let old = beside(&saves, "launcher-old");
    if !saves.exists() && old.is_dir() {
        log::warn!("a restore that broke off is undone");
        _ = rename(&old, &saves);
    }
}

/// Puts a backup back. Only the saves: achievements and settings stay as they are now, and come
/// from the backup only where there are none.
pub fn restore(port: &Port, places: &Places, at: &Where, b: &Backup) -> io::Result<()> {
    let s = port.saves.as_ref().ok_or(io::ErrorKind::NotFound)?;
    settle(port, at);
    let saves = folder(s, at);
    back_up(port, places, at, Why::BeforeRestore)?;
    // Beside the save folder and never in it, where the game would take them for saves.
    let (new, old) = (beside(&saves, "launcher-new"), beside(&saves, "launcher-old"));
    remove_folder(&new)?;
    match &b.kept {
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
            put_in_place(&new, &saves, &old)?;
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
        }
    }
    _ = remove_folder(&new);
    _ = remove_folder(&old);
    log::info!("a backup of {} from {} is back in place", port.port, stamp(b.at));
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

/// The releases whose saves there are, such as `CUSA03627`, the one saved last first.
fn titles(saves: &Path) -> Vec<String> {
    let users = std::fs::read_dir(saves).into_iter().flatten().flatten();
    let mut all: Vec<_> = users
        .flat_map(|u| std::fs::read_dir(u.path()).into_iter().flatten().flatten())
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let is = name.len() == 9 && name[..4].bytes().all(|b| b.is_ascii_uppercase()) && name[4..].bytes().all(|b| b.is_ascii_digit());
            let newest = files_in(&e.path()).iter().filter_map(|(_, p)| p.metadata().and_then(|m| m.modified()).ok()).max();
            is.then_some((newest, name))
        })
        .collect();
    all.sort_by(|a, b| b.cmp(a));
    all.into_iter().map(|(_, n)| n).collect()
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
        let title = titles(&saves).into_iter().next().or(i.title.clone()).unwrap_or_default();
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

/// Removes the saves from a folder the player chose, and nothing else that is in it.
pub fn remove(port: &Port, saves: &Path) {
    let Some(s) = &port.saves else { return };
    let places = s.import.iter().flat_map(|i| &i.free);
    let mut all: Vec<PathBuf> = places.map(|p| saves.join(p)).filter(|p| p.is_dir()).collect();
    if let Some(i) = &s.import {
        all.extend(std::fs::read_dir(saves).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir() && is_save(p, i) == Some(true)));
        for t in titles(saves) {
            all.push(saves.join("1").join(t));
        }
    }
    for p in all {
        if let Err(e) = remove_folder(&p) {
            log::warn!("a save can't be removed: {e}");
        }
    }
    _ = std::fs::remove_dir(saves.join("1"));
    _ = std::fs::remove_dir(saves);
}

/// Keeps the saves in another folder from now on, or in the usual one again. Where there are none yet,
/// those there are go along. They also stay where they were.
pub fn move_to(port: &Port, places: &Places, at: &Where, port_folder: &Path, chosen: Option<&Path>) -> io::Result<()> {
    let (s, w) = port.saves.as_ref().zip(port.keeps().and_then(|k| k.saves_setting.as_ref())).ok_or(io::ErrorKind::NotFound)?;
    let value = match chosen {
        None => w.usual.clone(),
        Some(p) => {
            let is = |p: &Path, n: &str| p.file_name().is_some_and(|f| f.eq_ignore_ascii_case(n));
            let to = match &w.own {
                Some(n) if !is(p, n) && !files_in(p).iter().any(|(f, _)| s.import.as_ref().is_some_and(|i| f.ends_with(&i.holds))) => p.join(n),
                _ => p.to_path_buf(),
            };
            to.to_string_lossy().into_owned()
        }
    };
    let from = folder(s, at);
    let file = at.player.join(port.settings.as_ref().map(|p| &p.file).ok_or(io::ErrorKind::NotFound)?);
    let before = crate::pc_settings::one(port, &at.player, &w.key).unwrap_or_else(|| w.usual.clone());
    crate::pc_settings::put(port, &file, &[(w.key.as_str(), value.as_str())])?;
    let now = crate::install::places_of(port, places, port_folder).ok_or(io::ErrorKind::NotFound)?;
    let to = folder(s, &now);
    let go = || {
        std::fs::create_dir_all(&to)?;
        if to != from && !to.starts_with(&from) && files_in(&to).is_empty() {
            for (n, f) in files_in(&from) {
                let to = to.join(n);
                std::fs::create_dir_all(to.parent().unwrap_or(&to))?;
                std::fs::copy(f, to)?;
            }
        }
        Ok(())
    };
    go().inspect_err(|_: &io::Error| _ = crate::pc_settings::put(port, &file, &[(w.key.as_str(), before.as_str())]))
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
            remove(&port, &new);
            assert!(!new.join(wanted).exists() && root.join("drive/mine.txt").is_file(), "{id}");
            move_to(&port, &places, &now, &home, None).unwrap();
            assert_eq!(crate::install::places_of(&port, &places, &home).unwrap().saves, None, "{id}");
        }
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
