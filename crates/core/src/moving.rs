//! Moves what a port can make again, its shaders and logs, to another folder or drive. The port reads in
//! a small file of its own where they are. Nothing is taken from the old folder before all of it is in the
//! new one.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use launcher_platform::Places;

use crate::catalog::Port;
use crate::files::{size_of, write_whole};
use crate::install::{Where, clear, usual_cache};
use crate::package::belongs;
use crate::swap::remove_folder;
use crate::trouble::{Trouble, disk};

/// Left free on the new drive, because shaders and logs go on growing there.
const SPARE: u64 = 500 << 20;

/// The folder a port's things go to when the player picks this one, and the folder that is written down.
fn target(own: &str, picked: &Path) -> (PathBuf, PathBuf) {
    match picked.parent() {
        Some(p) if picked.file_name().is_some_and(|n| n.eq_ignore_ascii_case(own)) => (picked.to_path_buf(), p.to_path_buf()),
        _ => (picked.join(own), picked.to_path_buf()),
    }
}

/// Whether one of two folders is in the other.
fn entwined(a: &Path, b: &Path) -> bool {
    let (a, b) = (launcher_platform::plain(a), launcher_platform::plain(b));
    a.starts_with(&b) || b.starts_with(&a)
}

/// Moves them into the folder the player picked, or back to the usual one. `far` hears how much is done, from
/// 0 to 1. A folder that has the port's things already is used as it is.
pub fn go(port: &Port, places: &Places, at: &Where, game: Option<&Path>, picked: Option<&Path>, cancel: &AtomicBool, far: &dyn Fn(f32)) -> Result<(), Trouble> {
    let keeps = port.keeps().ok_or(Trouble::NotThere)?;
    let m = keeps.cache_moved.as_ref().ok_or(Trouble::NotThere)?;
    let own = m.folder.rsplit('/').next().unwrap_or(&m.folder);
    let usual = usual_cache(port, places).ok_or(Trouble::NotThere)?;
    let (to, written) = match picked {
        Some(p) => target(own, p),
        None => (usual.clone(), PathBuf::new()),
    };
    let same = |a: &Path, b: &Path| launcher_platform::plain(a) == launcher_platform::plain(b);
    if same(&to, &at.cache) {
        return Ok(());
    }
    if entwined(&to, &at.cache) || entwined(&to, &at.player) || game.is_some_and(|g| entwined(&to, g)) {
        return Err(Trouble::BadPlace);
    }
    let record = at.player.join(&m.file);
    let write = || {
        if same(&to, &usual) {
            return match std::fs::remove_file(&record) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            };
        }
        write_whole(&record, format!("{} = {}\n", m.key, written.display()).as_bytes())
    };
    let there: Vec<String> = std::fs::read_dir(&to).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    if !there.is_empty() {
        if !there.iter().any(|n| belongs(&keeps.caches, n)) {
            return Err(Trouble::BadPlace);
        }
        log::info!("{} has the port's things already", to.display());
        return write().map_err(|e| disk("the new folder can't be written down", &e));
    }
    let made: Vec<PathBuf> = to.ancestors().take_while(|f| !f.exists()).map(Path::to_path_buf).collect();
    let undo = || {
        _ = remove_folder(&to);
        for f in &made {
            _ = std::fs::remove_dir(f);
        }
    };
    let done = carry(&at.cache, &to, &keeps.caches, cancel, far).and_then(|()| write().map_err(|e| disk("the new folder can't be written down", &e)));
    if let Err(e) = done {
        undo();
        return Err(e);
    }
    clear(&at.cache, &keeps.caches, &keeps.never, places);
    _ = std::fs::remove_dir(&at.cache);
    log::info!("{}'s shaders and logs are in {} now", port.port, to.display());
    Ok(())
}

/// Copies the named things of a folder into another one, each file whole.
fn carry(from: &Path, to: &Path, names: &[String], cancel: &AtomicBool, far: &dyn Fn(f32)) -> Result<(), Trouble> {
    std::fs::create_dir_all(to).map_err(|e| disk("the new folder can't be made", &e))?;
    let own: Vec<PathBuf> = std::fs::read_dir(from).into_iter().flatten().flatten().filter(|e| belongs(names, &e.file_name().to_string_lossy())).map(|e| e.path()).collect();
    let all: u64 = own.iter().map(|p| size_of(p)).sum();
    let free = launcher_platform::free_space(to).map_err(|e| disk("the free space isn't known", &e))?;
    if free < all + SPARE {
        return Err(Trouble::NoSpace(all + SPARE - free));
    }
    let mut done = 0;
    let mut left: Vec<(PathBuf, PathBuf)> = own.into_iter().map(|p| (p.clone(), to.join(p.file_name().unwrap_or_default()))).collect();
    while let Some((from, to)) = left.pop() {
        if cancel.load(Ordering::Relaxed) {
            return Err(Trouble::Cancelled);
        }
        let failed = |e: std::io::Error| disk(&format!("{} can't be copied", from.display()), &e);
        if from.is_dir() {
            std::fs::create_dir_all(&to).map_err(failed)?;
            for e in std::fs::read_dir(&from).map_err(failed)? {
                let e = e.map_err(failed)?;
                left.push((e.path(), to.join(e.file_name())));
            }
            continue;
        }
        let long = from.metadata().map_err(failed)?.len();
        if std::fs::copy(&from, &to).map_err(failed)? != long {
            return Err(failed(std::io::ErrorKind::UnexpectedEof.into()));
        }
        done += long;
        far(done as f32 / all.max(1) as f32);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(windows)]
    fn shaders_and_logs_move_and_come_back() {
        let root = std::env::temp_dir().join(format!("launcher-moving-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&root);
        let places = Places::test("Name", &root);
        places.prepare_test().unwrap();
        let port = crate::catalog::load().into_iter().find(|p| p.id == "regaliant").unwrap();
        let folder = places.home.join("Games/Regaliant");
        let now = || crate::install::places_of(&port, &places, &folder).unwrap();
        let put = |p: PathBuf| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, "x").unwrap();
        };
        let old = now();
        for f in ["logs/1/dsport.log", "shaders/a/b", "prepared.txt", "mine.txt"] {
            put(old.cache.join(f));
        }
        let stop = AtomicBool::new(false);
        let to = |p: Option<&Path>| go(&port, &places, &now(), Some(&root.join("game")), p, &stop, &|_| {});
        // Places that would get in the way of something.
        for bad in [root.join("game/inside"), old.player.join("x"), old.cache.join("deeper")] {
            assert_eq!(to(Some(&bad)), Err(Trouble::BadPlace), "{}", bad.display());
        }
        put(root.join("drive/taken/Regaliant/other.txt"));
        assert_eq!(to(Some(&root.join("drive/taken"))), Err(Trouble::BadPlace));
        assert_eq!(now().cache, old.cache);
        to(Some(&root.join("drive/new"))).unwrap();
        let new = root.join("drive/new/Regaliant");
        assert_eq!(now().cache, new);
        assert!(new.join("shaders/a/b").is_file() && new.join("logs/1/dsport.log").is_file() && new.join("prepared.txt").is_file());
        // What isn't the port's stays where it was.
        assert!(old.cache.join("mine.txt").is_file() && !old.cache.join("shaders").exists() && !new.join("mine.txt").exists());
        std::fs::remove_file(old.cache.join("mine.txt")).unwrap();
        to(None).unwrap();
        assert_eq!(now().cache, old.cache);
        assert!(old.cache.join("shaders/a/b").is_file() && !new.exists() && !old.player.join("cache-folder.txt").exists());
        std::fs::remove_dir_all(&root).unwrap();
    }
}
