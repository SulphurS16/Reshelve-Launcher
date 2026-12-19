//! The player's own copy of a game: where the port was told it is, whether a folder holds one the
//! port can use, and reading single files out of it. Nothing in it is ever changed, and nothing of
//! it leaves the player's PC.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::archive::Archive;
use crate::catalog::GameFiles;
use crate::files::write_whole;
use crate::install::first_line;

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
}

/// Why a folder can't be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrong {
    NotThere,
    OtherGame,
    OtherVersion,
    NotWhole,
    /// Its programs are still encrypted.
    Locked,
}

/// A copy's files, in a folder or in one archive.
pub enum Files {
    Folder(PathBuf),
    Archive(Box<Archive>),
}

impl Files {
    pub fn open(at: &Path) -> io::Result<Files> {
        if at.is_dir() { Ok(Files::Folder(at.to_path_buf())) } else { Archive::open(at).map(|a| Files::Archive(Box::new(a))) }
    }

    pub fn is_file(&self, name: &str) -> bool {
        match self {
            Files::Folder(f) => f.join(name).is_file(),
            Files::Archive(a) => a.is_file(name),
        }
    }

    pub fn is_folder(&self, name: &str) -> bool {
        match self {
            Files::Folder(f) => f.join(name).is_dir(),
            Files::Archive(a) => a.is_folder(name),
        }
    }

    /// A piece of a file, shorter where the file ends.
    pub fn read(&mut self, name: &str, from: u64, long: usize) -> io::Result<Vec<u8>> {
        match self {
            Files::Folder(f) => {
                let mut file = File::open(f.join(name))?;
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
            Files::Folder(f) => std::fs::metadata(f.join(name)).ok().map(|m| m.len()),
            Files::Archive(a) => a.size(name),
        }
    }
}

pub fn now(g: Option<&GameFiles>, player: &Path) -> Own {
    let Some(g) = g else { return Own::NotAsked };
    match first_line(&player.join(&g.record)).map(|l| PathBuf::from(l.trim_matches('"'))) {
        Some(p) if p.exists() => Own::Here(p),
        Some(p) => Own::Gone(p),
        None => Own::NotChosen,
    }
}

/// Tells the port where the copy is, the port's own way.
pub fn choose(g: &GameFiles, player: &Path, copy: &Path) -> io::Result<()> {
    write_whole(&player.join(&g.record), format!("{}\n", copy.display()).as_bytes())
}

const ABOUT: &str = "sce_sys/param.json";

/// Finds the copy a player points at: the folder itself, one inside it, or one packed into an
/// archive that lies there. Then it has to be the right game, in the right version, and whole.
pub fn check(g: &GameFiles, chosen: &Path) -> Result<PathBuf, Wrong> {
    let inside = |f: &Path| std::iter::once(f.to_path_buf()).chain(g.ids.iter().map(|id| f.join(format!("{id}-app0")))).find(|f| f.join(ABOUT).is_file());
    let below = |f: &Path| {
        let mut all: Vec<PathBuf> = std::fs::read_dir(f).into_iter().flatten().flatten().map(|e| e.path()).collect();
        all.sort();
        all
    };
    let packed = |f: &PathBuf| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("zar")) && f.is_file();
    let copy = Some(chosen.to_path_buf())
        .filter(packed)
        .or_else(|| inside(chosen))
        .or_else(|| below(chosen).iter().filter(|f| f.is_dir()).find_map(|f| inside(f)))
        .or_else(|| below(chosen).into_iter().find(packed))
        .ok_or(Wrong::NotThere)?;
    let mut files = Files::open(&copy).map_err(|e| {
        log::warn!("{} can't be read: {e}", copy.display());
        Wrong::NotWhole
    })?;
    if !files.is_file(ABOUT) {
        return Err(Wrong::NotThere);
    }
    let about = files.read(ABOUT, 0, 1 << 20).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()).ok_or(Wrong::NotWhole)?;
    let word = |k: &str| about.get(k).and_then(|v| v.as_str()).unwrap_or("").trim().to_owned();
    let (id, version) = (word("titleId"), word("contentVersion"));
    log::info!("{} is {id:?} in version {version:?}", copy.display());
    if !g.ids.contains(&id) {
        return Err(Wrong::OtherGame);
    }
    if version != g.version {
        return Err(Wrong::OtherVersion);
    }
    // All of its programs together, in the folder some copies keep the unlocked ones in, or as usual.
    let state = |files: &mut Files, at: &str| g.programs.iter().map(|p| program(files, &format!("{at}{p}"))).find(|p| *p != Ok(())).unwrap_or(Ok(()));
    match (state(&mut files, "decrypted/"), state(&mut files, "")) {
        (Ok(()), _) | (_, Ok(())) => {}
        (Err(Wrong::Locked), _) | (_, Err(Wrong::Locked)) => return Err(Wrong::Locked),
        _ => return Err(Wrong::NotWhole),
    }
    if let Some(f) = g.folders.iter().find(|f| !files.is_folder(f)) {
        log::info!("its folder {f} is missing");
        return Err(Wrong::NotWhole);
    }
    Ok(copy)
}

/// Whether a program can be read at all. The port itself has the last word when it starts.
fn program(files: &mut Files, name: &str) -> Result<(), Wrong> {
    /// A plain program, and the two kinds of wrapped ones that can hold a plain one.
    const KNOWN: [[u8; 4]; 3] = [*b"\x7fELF", [0x4f, 0x15, 0x3d, 0x1d], [0x54, 0x14, 0xf5, 0xee]];
    match files.read(name, 0, 4) {
        Ok(head) if head.len() < 4 => Err(Wrong::NotWhole),
        Ok(head) if KNOWN.iter().any(|k| *k == head[..]) => Ok(()),
        Ok(_) => Err(Wrong::Locked),
        Err(_) => Err(Wrong::NotWhole),
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// The files of a made-up copy that the port would take.
    pub fn made_up(g: &GameFiles, id: &str, version: &str) -> Vec<(String, Vec<u8>)> {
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

    #[test]
    fn only_a_whole_copy_of_the_right_game_is_taken() {
        let root = std::env::temp_dir().join(format!("launcher-game-files-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&root);
        let port = crate::catalog::load().into_iter().find(|p| p.id == "regaliant").unwrap();
        let g = port.game_files.as_ref().unwrap();
        let copy = root.join("dump/PPSA01342-app0");
        put(&copy, &made_up(g, "PPSA01342", &g.version));
        for chosen in [&copy, &root.join("dump"), &root] {
            assert_eq!(check(g, chosen), Ok(copy.clone()), "{}", chosen.display());
        }
        let program = copy.join("eboot.bin");
        std::fs::write(&program, b"garbled").unwrap();
        assert_eq!(check(g, &copy), Err(Wrong::Locked));
        // The unlocked ones beside it will do.
        put(&copy.join("decrypted"), &g.programs.iter().map(|p| (p.clone(), b"\x7fELF".to_vec())).collect::<Vec<_>>());
        assert_eq!(check(g, &copy), Ok(copy.clone()));
        std::fs::remove_dir_all(copy.join("decrypted")).unwrap();
        std::fs::remove_file(&program).unwrap();
        assert_eq!(check(g, &copy), Err(Wrong::NotWhole));
        put(&copy, &made_up(g, "PPSA01341", "01.006.000"));
        assert_eq!(check(g, &copy), Err(Wrong::OtherVersion));
        put(&copy, &made_up(g, "PPSA09999", &g.version));
        assert_eq!(check(g, &copy), Err(Wrong::OtherGame));
        put(&copy, &made_up(g, "PPSA01341", &g.version));
        std::fs::remove_dir_all(copy.join(&g.folders[0])).unwrap();
        assert_eq!(check(g, &copy), Err(Wrong::NotWhole));
        std::fs::remove_dir_all(&copy).unwrap();
        assert_eq!(check(g, &root), Err(Wrong::NotThere));

        // Packed into one file, which is found by its folder too.
        let all = made_up(g, "PPSA01341", &g.version);
        let all: Vec<(&str, &[u8])> = all.iter().map(|(n, b)| (n.as_str(), b.as_slice())).collect();
        let zar = root.join("dump/game.zar");
        std::fs::write(&zar, crate::archive::tests::pack(&all)).unwrap();
        assert_eq!(check(g, &zar), Ok(zar.clone()));
        assert_eq!(check(g, &root.join("dump")), Ok(zar.clone()));
        let player = root.join("player");
        assert_eq!(now(Some(g), &player), Own::NotChosen);
        choose(g, &player, &zar).unwrap();
        assert_eq!(now(Some(g), &player), Own::Here(zar.clone()));
        std::fs::remove_file(&zar).unwrap();
        assert_eq!(now(Some(g), &player), Own::Gone(zar));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
