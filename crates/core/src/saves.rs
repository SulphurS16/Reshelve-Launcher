//! Backups of a game's saves: the launcher's own, each one zip, and the ones the port makes. A restore
//! keeps what is there now as a backup first, and puts the whole save folder in place in one step.

use std::collections::BTreeMap;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

use launcher_platform::Places;
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

use crate::catalog::{OwnBackups, Port, Saves};
use crate::files::beside;
use crate::install::Where;
use crate::package::belongs;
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

/// All backups of a port's saves, the newest first.
pub fn list(port: &Port, places: &Places, at: &Where) -> Vec<Backup> {
    let Some(s) = &port.saves else { return Vec::new() };
    let mut all = Vec::new();
    for e in std::fs::read_dir(own_folder(places, &port.id)).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if let Some((at, rest)) = name.strip_suffix(".zip").and_then(read_stamp) {
            all.push(Backup { at, why: Why::read(rest), bytes: e.metadata().map_or(0, |m| m.len()), kept: Kept::Zip(e.path()) });
        }
    }
    if let Some(o) = &s.own_backups {
        all.extend(ports_own(o, &folder(s, at)));
    }
    all.sort_by_key(|b| std::cmp::Reverse(b.at));
    all
}

/// The backups the port made. Those of one moment belong together.
fn ports_own(o: &OwnBackups, saves: &Path) -> Vec<Backup> {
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
    let Some(root) = saves.parent() else { return Vec::new() };
    let mut found = Vec::new();
    walk(root, &o.at.split('/').collect::<Vec<_>>(), &Named::new(), &mut found);
    let mut by_time: BTreeMap<String, Backup> = BTreeMap::new();
    for (stamp, path, named) in found {
        let Some((at, rest)) = read_stamp(&stamp) else { continue };
        let of = named.iter().fold(o.of.clone(), |t, (k, v)| t.replace(&format!("{{{k}}}"), v));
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
        let old = list(port, places, at).into_iter().filter(|b| b.why == why).filter_map(|b| if let Kept::Zip(p) = b.kept { Some(p) } else { None });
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

/// Hands saves from elsewhere to the port, which takes them in at its next start. Says how many it
/// found in the folder the player chose.
pub fn import(port: &Port, places: &Places, at: &Where, chosen: &Path) -> io::Result<usize> {
    let Some((s, i)) = port.saves.as_ref().and_then(|s| Some((s, s.import.as_ref()?))) else { return Ok(0) };
    let found = saves_in(chosen, &i.saves, &i.holds, 6);
    if found.is_empty() {
        return Ok(0);
    }
    back_up(port, places, at, Why::BeforeImport)?;
    let to = at.player.join(&i.folder);
    let new = beside(&to, "launcher-new");
    remove_folder(&new)?;
    let mut taken = Vec::new();
    for f in &found {
        let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
        // The same save twice, such as a copy of it further down: the first one counts.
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
        let name = format!("{} (before {})", i.folder, stamp(jiff::Timestamp::now().as_second()));
        rename(&to, &at.player.join(name))?;
    }
    remove_folder(&to)?;
    rename(&new, &to)?;
    let file = port.settings.as_ref().map(|p| &p.file).ok_or(io::ErrorKind::NotFound)?;
    crate::pc_settings::put(&at.player.join(file), std::iter::once((i.key.as_str(), i.value.as_str())))?;
    log::info!("{} saves wait for {} to take them in from {}", taken.len(), port.port, s.folder);
    Ok(taken.len())
}

fn saves_in(folder: &Path, names: &[String], holds: &str, deep: u32) -> Vec<PathBuf> {
    let own = folder.file_name().is_some_and(|n| belongs(names, &n.to_string_lossy())) && folder.join(holds).is_file();
    if own {
        return vec![folder.to_path_buf()];
    }
    let mut below: Vec<PathBuf> = std::fs::read_dir(folder).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect();
    below.sort();
    if deep == 0 { Vec::new() } else { below.iter().flat_map(|f| saves_in(f, names, holds, deep - 1)).collect() }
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
        let places = Places::test("Launcher", &root);
        let port = crate::catalog::load().into_iter().find(|p| p.id == "regaliant").unwrap();
        let player = places.roaming.join("Regaliant");
        let at = Where { player: player.clone(), cache: places.local.join("Regaliant"), logs: None, saves: None };
        assert!(back_up(&port, &places, &at, Why::ByHand).unwrap().is_none());
        let one = "saves/1/PPSA01341/SAVEDATA0PlayerProfile0";
        let other = "saves/1/PPSA01341/SAVEDATA0OptionsProfile0/USR-DATA";
        put(&player, &[(&format!("{one}/USR-DATA"), "first"), (&format!("{one}/sce_sys/param.bin"), "p"), (other, "options"), ("achievements.txt", "trophy 1 5"), ("pcsettings.txt", "a = 1")]);
        back_up(&port, &places, &at, Why::ByHand).unwrap().unwrap();
        back_up(&port, &places, &at, Why::ByHand).unwrap().unwrap();
        assert_eq!(list(&port, &places, &at).len(), 2);

        // Played on since: a newer save, a file that wasn't there, one more achievement, no settings.
        put(&player, &[(&format!("{one}/USR-DATA"), "second"), (&format!("{one}/new"), "x"), ("achievements.txt", "trophy 1 5\ntrophy 2 9")]);
        std::fs::remove_file(player.join("pcsettings.txt")).unwrap();
        let b = list(&port, &places, &at).into_iter().find(|b| b.why == Why::ByHand).unwrap();
        restore(&port, &places, &at, &b).unwrap();
        let read = |n: &str| std::fs::read_to_string(player.join(n)).unwrap_or_default();
        assert_eq!((read(&format!("{one}/USR-DATA")).as_str(), read(other).as_str()), ("first", "options"));
        assert!(!player.join(one).join("new").exists());
        assert!(read("achievements.txt").contains("trophy 2") && read("pcsettings.txt") == "a = 1");
        // And what was there before the restore is a backup too.
        let b = list(&port, &places, &at).into_iter().find(|b| b.why == Why::BeforeRestore).unwrap();
        restore(&port, &places, &at, &b).unwrap();
        assert_eq!(read(&format!("{one}/USR-DATA")), "second");

        // The port's own, two saves of one moment in one line.
        let own = "save-backups/1/PPSA01341";
        put(&player, &[(&format!("{own}/SAVEDATA0PlayerProfile0/20261216-080132/USR-DATA"), "older"), (&format!("{own}/SAVEDATA0OptionsProfile0/20261216-080132/USR-DATA"), "older options"), (&format!("{own}/SAVEDATA0PlayerProfile0/20261210-080132-before-import/USR-DATA"), "oldest"), (&format!("{own}/SAVEDATA0PlayerProfile0/nonsense/USR-DATA"), "")]);
        let all = list(&port, &places, &at);
        let b = all.iter().find(|b| b.why == Why::ByGame).unwrap();
        assert_eq!((b.at, matches!(&b.kept, Kept::Own(v) if v.len() == 2)), (1_797_408_092, true));
        assert!(all.iter().any(|b| b.why == Why::BeforeImport && matches!(b.kept, Kept::Own(_))));
        restore(&port, &places, &at, b).unwrap();
        assert_eq!((read(&format!("{one}/USR-DATA")).as_str(), read(other).as_str()), ("older", "older options"));
        assert!(!player.join(one).join("sce_sys").exists());
        assert!(std::fs::read_dir(&player).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().contains("launcher-")));

        // Saves from elsewhere, handed to the port its own way.
        put(&root, &[("stick/PS5/PPSA01342/SAVEDATA0PlayerProfile0/USR-DATA", "from a console"), ("stick/other/notes.txt", "")]);
        assert_eq!(import(&port, &places, &at, &root.join("stick/other")).unwrap(), 0);
        put(&player, &[("PS5 Saves/mine/USR-DATA", "waiting")]);
        assert_eq!(import(&port, &places, &at, &root.join("stick")).unwrap(), 1);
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

    #[test]
    fn times_are_written_as_the_ports_write_them() {
        assert_eq!(stamp(1_797_408_092), "20261216-080132");
        assert_eq!(read_stamp("20261216-080132-before-import"), Some((1_797_408_092, "-before-import")));
        assert_eq!(read_stamp("2026-12-16"), None);
        assert_eq!(read_stamp("20261316-080132"), None);
    }
}
