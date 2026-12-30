//! The player's own copy of a game: where the port was told it is, whether a folder holds one the
//! port can use, and reading single files out of it. Nothing in it is ever changed, and nothing of
//! it leaves the player's PC.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::archive::Archive;
use crate::catalog::{Port, Rules, There};
use crate::files::write_whole;
use crate::install::first_line;
use crate::pc_settings;

/// Where the player's copy is, as the port knows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Own {
    /// The port doesn't have to be told.
    #[default]
    NotAsked,
    NotChosen,
    Here(PathBuf),
    /// It was chosen once and isn't there now, such as on a drive that is away.
    Gone(PathBuf),
}

impl Own {
    /// Whether the game can be started.
    pub fn ready(&self) -> bool {
        matches!(self, Own::NotAsked | Own::Here(_))
    }

    pub fn path(&self) -> Option<&Path> {
        match self {
            Own::Here(p) | Own::Gone(p) => Some(p),
            _ => None,
        }
    }
}

/// A copy's files, in a folder or in several of which the first that has something counts, or in one
/// archive.
pub enum Files {
    Folders(Vec<PathBuf>),
    Archive(Box<Archive>),
}

impl Files {
    pub fn open(at: &Path) -> io::Result<Files> {
        if at.is_dir() { Ok(Files::Folders(vec![at.to_path_buf()])) } else { Archive::open(at).map(|a| Files::Archive(Box::new(a))) }
    }

    pub fn is_file(&self, name: &str) -> bool {
        match self {
            Files::Folders(f) => f.iter().any(|f| f.join(name).is_file()),
            Files::Archive(a) => a.is_file(name),
        }
    }

    pub fn is_folder(&self, name: &str) -> bool {
        match self {
            Files::Folders(f) => f.iter().any(|f| f.join(name).is_dir()),
            Files::Archive(a) => a.is_folder(name),
        }
    }

    /// A piece of a file, shorter where the file ends.
    pub fn read(&mut self, name: &str, from: u64, long: usize) -> io::Result<Vec<u8>> {
        match self {
            Files::Folders(f) => {
                let at = f.iter().map(|f| f.join(name)).find(|p| p.is_file()).ok_or(io::ErrorKind::NotFound)?;
                let mut file = File::open(at)?;
                file.seek(SeekFrom::Start(from))?;
                let mut out = Vec::new();
                file.take(long as u64).read_to_end(&mut out)?;
                Ok(out)
            }
            Files::Archive(a) => a.read(name, from, long),
        }
    }

    pub fn size(&self, name: &str) -> Option<u64> {
        match self {
            Files::Folders(f) => f.iter().find_map(|f| std::fs::metadata(f.join(name)).ok()).map(|m| m.len()),
            Files::Archive(a) => a.size(name),
        }
    }
}

pub fn now(port: &Port, player: &Path) -> Own {
    let Some(g) = &port.game_files else { return Own::NotAsked };
    let said = match (&g.record, &g.setting) {
        (Some(f), _) => first_line(&player.join(f)).map(|l| l.trim_matches('"').to_owned()),
        (_, Some(k)) => pc_settings::one(port, player, k).map(|v| v.trim_matches('"').to_owned()),
        _ => None,
    };
    match said.filter(|p| !p.is_empty()).map(PathBuf::from) {
        Some(p) if p.exists() => Own::Here(own_folder(&g.ids, p)),
        Some(p) => Own::Gone(p),
        None => Own::NotChosen,
    }
}

/// Tells the port where the copy is, the port's own way.
pub fn choose(port: &Port, player: &Path, copy: &Path) -> io::Result<()> {
    let g = port.game_files.as_ref().ok_or(io::ErrorKind::NotFound)?;
    match (&g.record, &g.setting) {
        (Some(f), _) => write_whole(&player.join(f), format!("{}\n", copy.display()).as_bytes()),
        (_, Some(k)) => pc_settings::write(port, player, k, &copy.to_string_lossy()),
        _ => Ok(()),
    }
}

/// The folders in a folder, sorted. Somebody may point at a whole drive, so there is an end to it.
fn below(f: &Path) -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(f).into_iter().flatten().flatten().take(2000).filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect();
    all.sort();
    all
}

/// The number a folder's game has with the console's maker, such as `CUSA00004`.
fn title(folder: &Path) -> Option<String> {
    let found = |b: &[u8]| {
        let at = b.windows(9).position(|w| (w.starts_with(b"CUSA") || w.starts_with(b"PPSA")) && w[4..].iter().all(u8::is_ascii_digit))?;
        Some(String::from_utf8_lossy(&b[at..at + 9]).into_owned())
    };
    let about = std::fs::read(folder.join("sce_sys/param.sfo")).ok().filter(|b| b.len() < 1 << 20);
    about.and_then(|b| found(&b)).or_else(|| found(folder.file_name()?.to_string_lossy().as_bytes()))
}

/// Whether a folder is a game's or an update's itself, and not one around it.
fn is_part(f: &Path) -> bool {
    f.join("sce_sys").is_dir() || f.join("eboot.bin").is_file()
}

/// Of a folder around several games this one's own, as the ports choose it: the first of its releases that is there.
/// Any other folder is what it is.
pub fn own_folder(ids: &[String], said: PathBuf) -> PathBuf {
    if ids.is_empty() || !said.is_dir() || is_part(&said) {
        return said;
    }
    let all: Vec<(PathBuf, Option<String>)> = parts(&said).into_iter().skip(1).map(|f| (f.clone(), title(&f))).collect();
    ids.iter().find_map(|i| all.iter().find(|(_, t)| t.as_ref() == Some(i))).map(|(f, _)| f.clone()).unwrap_or(said)
}

/// The folders a copy may be spread over, the one that was chosen first: folders in it, and the same
/// game's others beside it, where its update may be.
pub fn parts(copy: &Path) -> Vec<PathBuf> {
    let mut all = vec![copy.to_path_buf()];
    if is_part(copy) {
        if let (Some(id), Some(parent)) = (title(copy), copy.parent()) {
            all.extend(below(parent).into_iter().filter(|f| f != copy && is_part(f) && title(f).as_ref() == Some(&id)));
        }
    } else {
        for f in below(copy) {
            if is_part(&f) { all.push(f) } else { all.extend(below(&f).into_iter().filter(|f| is_part(f))) }
        }
    }
    all
}

/// Whether a copy has something its settings can be set to, such as a language. None while there is no
/// telling.
pub fn has(own: &Own, t: &There, value: &str) -> Option<bool> {
    let Own::Here(copy) = own else { return None };
    if t.at.is_empty() {
        return None;
    }
    let name = match t.names.get(value) {
        Some(n) => n.as_str(),
        None if t.names.is_empty() => value,
        None => return Some(false),
    };
    let there = |rel: &str| {
        if copy.is_file() {
            return Archive::open(copy).is_ok_and(|a| a.is_file(rel) || a.is_folder(rel));
        }
        parts(copy).iter().any(|f| f.join(rel).metadata().is_ok_and(|m| m.is_dir() || m.len() > t.over))
    };
    Some(name.split('|').any(|n| there(&t.at.replace("{}", n))))
}

const ABOUT: &str = "sce_sys/param.json";

/// What a player is told of their copy, in the words of the ports' own launchers (`words::heard`).
pub type Said = Vec<String>;

/// Finds the copy a player points at: the folder itself, one inside it, or one packed into an archive that
/// lies there. Then it has to be the right game, in the right version, and whole. The update may lie in a
/// folder of its own near it. What is said of a copy that can be used comes with it.
pub fn check(game: &str, called: &str, r: &Rules, chosen: &Path) -> Result<(PathBuf, Said), Said> {
    let no = |t: String| Err(vec![t]);
    let packed = |f: &PathBuf| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("zar")) && f.is_file();
    let zar = Some(chosen.to_path_buf()).filter(packed).or_else(|| {
        let mut all: Vec<PathBuf> = std::fs::read_dir(chosen).into_iter().flatten().flatten().map(|e| e.path()).filter(packed).collect();
        all.sort();
        all.into_iter().next().filter(|_| cards(chosen).is_empty())
    });
    let (copy, folders) = match zar {
        Some(z) => (z.clone(), vec![z]),
        None => {
            let mut all = cards(chosen);
            let whole = |f: &[&Path]| r.folders.iter().all(|d| f.iter().any(|f| f.join(d).is_dir()));
            all.sort_by_key(|(f, id, _)| (!r.ids.contains(id), !whole(&[f])));
            let Some((app, id, version)) = all.into_iter().next() else { return no("The game isn't in this folder.".into()) };
            if !r.ids.contains(&id) {
                return no(format!("This is {id}. The port needs {game}."));
            }
            // The same release's other folders, the nearest first.
            let near = || {
                let around = std::iter::once(app.as_path()).chain(app.ancestors().skip(1).take(2));
                around.flat_map(|f| below(f).into_iter().flat_map(|f| cards_at(&f)).collect::<Vec<_>>()).filter(|(f, i, _)| *f != app && *i == id).collect::<Vec<_>>()
            };
            match version == r.version {
                true if whole(&[&app]) => (app.clone(), vec![app]),
                // An update by itself. The game has to be near it.
                true => match near().into_iter().find(|(f, ..)| whole(&[f, &app])) {
                    Some((game, ..)) => (game.clone(), vec![app, game]),
                    None => (app.clone(), vec![app]),
                },
                false => match near().into_iter().find(|(.., v)| *v == r.version) {
                    Some((update, ..)) if whole(&[&update]) => (update.clone(), vec![update]),
                    Some((update, ..)) => (app.clone(), vec![update, app]),
                    None => return no(format!("Update {called} is missing. Put it in the game's folder or beside it.")),
                },
            }
        }
    };
    let mut files = match folders.as_slice() {
        [z] if z.is_file() => Files::open(z).map_err(|e| {
            log::warn!("{} can't be read: {e}", z.display());
            vec!["The archive can't be read. It may be damaged.".to_owned()]
        })?,
        _ => Files::Folders(folders),
    };
    let Some((id, version)) = card(&mut files) else { return no("The game isn't in this folder.".into()) };
    log::info!("{} is {id:?} in version {version:?}", copy.display());
    if !r.ids.contains(&id) {
        return no(format!("This is {id}. The port needs {game}."));
    }
    if version != r.version {
        return no(format!("Update {called} is missing. Put it in the game's folder or beside it."));
    }
    if let Some(f) = r.folders.iter().find(|f| !files.is_folder(f)) {
        return no(format!("{f} is missing."));
    }
    // Each program in the folder some copies keep the unlocked ones in, or as usual.
    for p in &r.programs {
        let state = [program(&mut files, &format!("decrypted/{p}")), program(&mut files, p)];
        if state.contains(&Exe::Fine) {
            continue;
        }
        let name = p.rsplit('/').next().unwrap_or(p);
        return no(if state.contains(&Exe::Locked) { format!("{name} is still encrypted. The port needs decrypted files.") } else { format!("{name} is missing.") });
    }
    let notes = if r.tried.contains(&id) { Vec::new() } else { vec![format!("{id} is untested but should work.")] };
    Ok((copy, notes))
}

/// The games in a folder or two folders down, each with its number and version.
fn cards(folder: &Path) -> Vec<(PathBuf, String, String)> {
    let own = cards_at(folder);
    if !own.is_empty() {
        return own;
    }
    below(folder).into_iter().flat_map(|f| Some(cards_at(&f)).filter(|c| !c.is_empty()).unwrap_or_else(|| below(&f).iter().flat_map(|f| cards_at(f)).collect())).collect()
}

fn cards_at(folder: &Path) -> Vec<(PathBuf, String, String)> {
    let mut f = Files::Folders(vec![folder.to_path_buf()]);
    card(&mut f).map(|(id, v)| (folder.to_path_buf(), id, v)).into_iter().collect()
}

fn card(files: &mut Files) -> Option<(String, String)> {
    let about: serde_json::Value = serde_json::from_slice(&files.read(ABOUT, 0, 1 << 20).ok()?).ok()?;
    let word = |k: &str| about.get(k).and_then(|v| v.as_str()).map(|v| v.trim().to_owned());
    Some((word("titleId")?, word("contentVersion")?))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Exe {
    Fine,
    Locked,
    Missing,
}

/// Whether a program can be read at all. The port itself has the last word when it starts.
fn program(files: &mut Files, name: &str) -> Exe {
    /// A plain program, and the two kinds of wrapped ones that can hold a plain one.
    const KNOWN: [[u8; 4]; 3] = [*b"\x7fELF", [0x4f, 0x15, 0x3d, 0x1d], [0x54, 0x14, 0xf5, 0xee]];
    match files.read(name, 0, 4) {
        Ok(head) if head.len() == 4 => {
            if KNOWN.iter().any(|k| *k == head[..]) { Exe::Fine } else { Exe::Locked }
        }
        _ => Exe::Missing,
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// The files of a made-up copy that the port would take.
    pub fn made_up(g: &Rules, id: &str, version: &str) -> Vec<(String, Vec<u8>)> {
        let mut all = vec![(ABOUT.to_owned(), format!("{{\"titleId\": \"{id}\", \"contentVersion\": \"{version}\"}}").into_bytes())];
        all.extend(g.programs.iter().map(|p| (p.clone(), b"\x7fELF and so on".to_vec())));
        all.extend(g.folders.iter().map(|f| (format!("{f}/a"), vec![1])));
        all
    }

    fn put(root: &Path, files: &[(String, Vec<u8>)]) {
        for (n, b) in files {
            std::fs::create_dir_all(root.join(n).parent().unwrap()).unwrap();
            std::fs::write(root.join(n), b).unwrap();
        }
    }

    fn port(id: &str) -> Port {
        crate::catalog::load().into_iter().find(|p| p.id == id).unwrap()
    }

    #[test]
    fn only_a_whole_copy_of_the_right_game_is_taken() {
        let root = std::env::temp_dir().join(format!("launcher-game-files-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&root);
        let port = port("regaliant");
        let g = port.game_files.as_ref().unwrap().rules.as_ref().unwrap();
        let check = |at: &Path| check("Demon's Souls", "1.07", g, at);
        let copy = root.join("dump/PPSA01342-app0");
        put(&copy, &made_up(g, "PPSA01342", &g.version));
        for chosen in [&copy, &root.join("dump"), &root] {
            assert_eq!(check(chosen), Ok((copy.clone(), vec![])), "{}", chosen.display());
        }
        let wrong = |at: &Path| check(at).unwrap_err()[0].clone();
        let program = copy.join("eboot.bin");
        std::fs::write(&program, b"garbled").unwrap();
        assert_eq!(wrong(&copy), "eboot.bin is still encrypted. The port needs decrypted files.");
        // The unlocked ones beside it will do.
        put(&copy.join("decrypted"), &g.programs.iter().map(|p| (p.clone(), b"\x7fELF".to_vec())).collect::<Vec<_>>());
        assert!(check(&copy).is_ok());
        std::fs::remove_dir_all(copy.join("decrypted")).unwrap();
        std::fs::remove_file(&program).unwrap();
        assert_eq!(wrong(&copy), "eboot.bin is missing.");
        put(&copy, &made_up(g, "PPSA01341", "01.006.000"));
        assert_eq!(wrong(&copy), "Update 1.07 is missing. Put it in the game's folder or beside it.");
        // The update in a folder of its own beside it, whichever of the two is chosen.
        let update = root.join("dump/PPSA01341-patch0");
        put(&update, &made_up(g, "PPSA01341", &g.version).into_iter().filter(|(n, _)| !n.starts_with("levels")).collect::<Vec<_>>());
        for chosen in [&copy, &update, &root.join("dump")] {
            assert_eq!(check(chosen), Ok((copy.clone(), vec![])), "{}", chosen.display());
        }
        std::fs::remove_dir_all(&update).unwrap();
        put(&copy, &made_up(g, "PPSA01339", &g.version));
        assert_eq!(check(&copy), Ok((copy.clone(), vec!["PPSA01339 is untested but should work.".to_owned()])));
        put(&copy, &made_up(g, "PPSA09999", &g.version));
        assert_eq!(wrong(&copy), "This is PPSA09999. The port needs Demon's Souls.");
        put(&copy, &made_up(g, "PPSA01341", &g.version));
        std::fs::remove_dir_all(copy.join(&g.folders[0])).unwrap();
        assert_eq!(wrong(&copy), "cp11demonssouls is missing.");
        std::fs::remove_dir_all(&copy).unwrap();
        assert_eq!(wrong(&root), "The game isn't in this folder.");

        // Packed into one file, which is found by its folder too.
        let all = made_up(g, "PPSA01341", &g.version);
        let all: Vec<(&str, &[u8])> = all.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
        let zar = root.join("dump/game.zar");
        std::fs::write(&zar, crate::archive::tests::pack(&all)).unwrap();
        assert_eq!((check(&zar).unwrap().0, check(&root.join("dump")).unwrap().0), (zar.clone(), zar.clone()));
        let player = root.join("player");
        assert_eq!(now(&port, &player), Own::NotChosen);
        choose(&port, &player, &zar).unwrap();
        assert_eq!(now(&port, &player), Own::Here(zar.clone()));
        std::fs::remove_file(&zar).unwrap();
        assert_eq!(now(&port, &player), Own::Gone(zar));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_copy_in_two_folders_is_one_and_its_languages_are_known() {
        let root = std::env::temp_dir().join(format!("launcher-game-parts-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&root);
        let port = port("iss");
        let (game, update, other) = (root.join("games/CUSA00004"), root.join("games/CUSA00004-patch"), root.join("games/CUSA00575"));
        for f in [&game, &update, &other] {
            put(f, &[("eboot.bin".into(), vec![1]), ("sce_sys/param.sfo".into(), format!("..TITLE_ID..{}..", &f.file_name().unwrap().to_string_lossy()[..9]).into_bytes())]);
        }
        put(&game, &[("art/cache/lang_german_text.xpps".into(), vec![0; 2000]), ("art/cache/lang_french_text.xpps".into(), vec![0; 10])]);
        assert_eq!(parts(&update), [update.clone(), game.clone()]);
        assert_eq!(parts(&root.join("games")).len(), 4);
        let player = root.join("player");
        // Of the folder around both games each port has its own.
        choose(&port, &player, &root.join("games")).unwrap();
        assert_eq!(now(&port, &player), Own::Here(game.clone()));
        let first_light = super::tests::port("ifl");
        choose(&first_light, &player, &root.join("games")).unwrap();
        assert_eq!(now(&first_light, &player), Own::Here(other.clone()));
        choose(&port, &player, &update).unwrap();
        assert!(std::fs::read_to_string(player.join("settings.ini")).unwrap().starts_with("[game]\nfolder = "));
        let own = now(&port, &player);
        assert_eq!(own, Own::Here(update));
        let t = port.row("game.language").unwrap().there.as_ref().unwrap();
        assert_eq!((has(&own, t, "german"), has(&own, t, "french"), has(&Own::NotChosen, t, "german")), (Some(true), Some(false), None));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
