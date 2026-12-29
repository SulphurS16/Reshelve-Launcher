//! Putting a port's program files in place, all of them or none. What was there moves aside first and
//! stays until the next time, so going back is the same thing the other way round. A journal on the
//! disk says how far it got: after a power cut the next start puts everything back as it was.
//!
//! Everything happens inside the port's own folder, in a hidden `.launcher` folder there, so each step
//! is a rename on one drive. Only the files named are ever touched. The player's own files aren't.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::files::{read_own, write_own};
use crate::trouble::{Trouble, disk};
use crate::version::Version;

/// The launcher's own folder inside a port's folder.
pub const FOLDER: &str = ".launcher";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
struct Journal {
    /// The files that move aside, and the ones that take their place.
    old: Vec<String>,
    new: Vec<String>,
}

/// A version and the files it is made of.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Set {
    pub version: Version,
    pub files: Vec<String>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Sets {
    /// What is in place.
    now: Option<Set>,
    /// What was there before, kept for going back.
    before: Option<Set>,
}

pub struct Swap {
    root: PathBuf,
    own: PathBuf,
}

impl Swap {
    pub fn in_folder(root: &Path) -> Swap {
        Swap { root: root.to_path_buf(), own: root.join(FOLDER) }
    }

    fn journal(&self) -> PathBuf {
        self.own.join("journal.toml")
    }

    /// Where the new files are unpacked to, empty.
    pub fn fresh(&self) -> Result<PathBuf, Trouble> {
        let new = self.own.join("new");
        let made = remove_folder(&new).and_then(|()| std::fs::create_dir_all(&new));
        made.map_err(|e| disk("the folder can't be written to", &e))?;
        launcher_platform::hide(&self.own);
        Ok(new)
    }

    /// Moves the old files aside and the new ones into place. If any of it fails, all of it is undone.
    pub fn place(&self, old: Option<&Set>, new: &Set) -> Result<(), Trouble> {
        let mut aside: BTreeSet<&str> = old.iter().flat_map(|k| &k.files).map(String::as_str).collect();
        // A file in the way that nobody recorded moves aside too, and so is never lost.
        aside.extend(new.files.iter().map(String::as_str));
        let aside: Vec<String> = aside.into_iter().filter(|f| self.root.join(f).is_file()).map(str::to_owned).collect();
        let journal = Journal { old: aside, new: new.files.clone() };
        let work = || -> std::io::Result<()> {
            remove_folder(&self.own.join("old"))?;
            write_own(&self.journal(), &journal)?;
            for f in &journal.old {
                rename(&self.root.join(f), &self.own.join("old").join(f))?;
            }
            for f in &journal.new {
                rename(&self.own.join("new").join(f), &self.root.join(f))?;
            }
            write_own(&self.sets(), &Sets { now: Some(new.clone()), before: old.cloned() })?;
            std::fs::remove_file(self.journal())
        };
        work().map_err(|e| {
            let t = disk("the files can't be put in place", &e);
            self.undo();
            t
        })?;
        _ = remove_folder(&self.own.join("new"));
        self.tidy(&journal.old);
        Ok(())
    }

    /// Puts back what a broken-off swap moved. Says whether there was one.
    pub fn undo(&self) -> bool {
        if !self.journal().is_file() {
            return false;
        }
        let j: Journal = read_own(&self.journal());
        log::warn!("a change that broke off is undone");
        let mut whole = true;
        for f in &j.new {
            // A new file is in place only once it has left the folder it was unpacked to.
            if !self.own.join("new").join(f).exists() && (j.old.contains(f) == self.own.join("old").join(f).exists()) {
                _ = std::fs::remove_file(self.root.join(f));
            }
        }
        for f in &j.old {
            let kept = self.own.join("old").join(f);
            if kept.exists() && let Err(e) = rename(&kept, &self.root.join(f)) {
                log::error!("{f} could not be put back: {e}");
                whole = false;
            }
        }
        if whole {
            _ = std::fs::remove_file(self.journal());
            _ = remove_folder(&self.own.join("new"));
            _ = remove_folder(&self.own.join("old"));
            self.tidy(&j.new);
        }
        true
    }

    fn sets(&self) -> PathBuf {
        self.own.join("versions.toml")
    }

    /// What the last swap put in place.
    pub fn now(&self) -> Option<Set> {
        read_own::<Sets>(&self.sets()).now
    }

    /// The version that can be gone back to, if its files are all still there.
    pub fn before(&self) -> Option<Set> {
        let s: Sets = read_own(&self.sets());
        s.before.filter(|k| !k.files.is_empty() && k.files.iter().all(|f| self.own.join("old").join(f).is_file()))
    }

    /// Goes back to the version before this one, which is then the one to go back to.
    pub fn back(&self) -> Result<Set, Trouble> {
        let (now, before) = (self.now(), self.before().ok_or(Trouble::NotThere)?);
        let new = self.fresh()?;
        let taken = remove_folder(&new).and_then(|()| rename(&self.own.join("old"), &new));
        taken.map_err(|e| disk("the version before can't be taken", &e))?;
        self.place(now.as_ref(), &before)?;
        Ok(before)
    }

    /// Removes the launcher's own folder in a port's folder.
    pub fn forget(&self) {
        _ = remove_folder(&self.own);
    }

    /// Removes the launcher's own folder, and the port's folder with it when nothing else is in it.
    pub fn remove(&self) {
        self.forget();
        _ = std::fs::remove_dir(&self.root);
    }

    /// Removes the folders that held these files and are empty now.
    pub fn tidy(&self, files: &[String]) {
        let mut folders: BTreeSet<&str> = BTreeSet::new();
        for f in files {
            folders.extend(f.match_indices('/').map(|(i, _)| &f[..i]));
        }
        for f in folders.iter().rev() {
            _ = std::fs::remove_dir(self.root.join(f));
        }
    }
}

/// Moves a file, patient with a virus scanner that looks at a new program for a moment.
pub fn rename(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(p) = to.parent() {
        std::fs::create_dir_all(p)?;
    }
    patient(|| std::fs::rename(from, to))
}

pub fn remove_file(path: &Path) -> std::io::Result<()> {
    patient(|| match std::fs::remove_file(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        r => r,
    })
}

pub fn remove_folder(path: &Path) -> std::io::Result<()> {
    patient(|| match std::fs::remove_dir_all(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        r => r,
    })
}

fn patient(what: impl Fn() -> std::io::Result<()>) -> std::io::Result<()> {
    use std::io::ErrorKind::{DirectoryNotEmpty, PermissionDenied, ResourceBusy};
    /// Windows' answer while another program holds a file open.
    const IN_USE: i32 = 32;
    let mut wait = 40;
    loop {
        let r = what();
        let passing = matches!(&r, Err(e) if matches!(e.kind(), PermissionDenied | ResourceBusy | DirectoryNotEmpty) || e.raw_os_error() == Some(IN_USE));
        if !passing || wait > 3000 {
            return r;
        }
        std::thread::sleep(Duration::from_millis(wait));
        wait *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Drop for Folder {
        fn drop(&mut self) {
            _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn folder(name: &str) -> Folder {
        let f = Folder(std::env::temp_dir().join(format!("launcher-swap-{name}-{}", std::process::id())));
        _ = std::fs::remove_dir_all(&f.0);
        std::fs::create_dir_all(&f.0).unwrap();
        f
    }

    fn put(root: &Path, files: &[(&str, &str)]) {
        for (n, t) in files {
            std::fs::create_dir_all(root.join(n).parent().unwrap()).unwrap();
            std::fs::write(root.join(n), t).unwrap();
        }
    }

    fn all(root: &Path) -> Vec<(String, String)> {
        fn walk(root: &Path, at: &Path, out: &mut Vec<(String, String)>) {
            for e in std::fs::read_dir(at).unwrap().flatten() {
                if e.file_type().unwrap().is_dir() {
                    if e.file_name() != FOLDER {
                        walk(root, &e.path(), out);
                    }
                } else {
                    out.push((e.path().strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"), std::fs::read_to_string(e.path()).unwrap()));
                }
            }
        }
        let mut out = Vec::new();
        walk(root, root, &mut out);
        out.sort();
        out
    }

    fn strings(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn new_files_take_the_place_of_old_ones_and_back() {
        let f = folder("there");
        let s = Swap::in_folder(&f.0);
        put(&f.0, &[("t.exe", "1"), ("gone/a.dll", "1"), ("up/mine.dll", "mine"), ("settings.txt", "mine")]);
        let one = Set { version: "1".parse().unwrap(), files: strings(&["t.exe", "gone/a.dll"]) };
        let two = Set { version: "2".parse().unwrap(), files: strings(&["t.exe", "up/b.dll"]) };
        put(&s.fresh().unwrap(), &[("t.exe", "2"), ("up/b.dll", "2")]);
        s.place(Some(&one), &two).unwrap();
        let now = [("settings.txt", "mine"), ("t.exe", "2"), ("up/b.dll", "2"), ("up/mine.dll", "mine")].map(|(a, b)| (a.to_owned(), b.to_owned()));
        assert_eq!(all(&f.0), now);
        assert!(!f.0.join("gone").exists(), "an empty folder is left behind");
        assert_eq!((s.before(), s.now()), (Some(one), Some(two)));
    }

    #[test]
    fn a_swap_that_breaks_off_anywhere_is_undone() {
        // Stops after every possible number of moves, as a power cut would.
        let (old, new) = (strings(&["t.exe", "up/a.dll", "x/old.txt"]), strings(&["t.exe", "up/a.dll", "y/new.txt"]));
        for stop in 0..=old.len() + new.len() {
            let f = folder(&format!("cut{stop}"));
            let s = Swap::in_folder(&f.0);
            put(&f.0, &[("t.exe", "1"), ("up/a.dll", "1"), ("x/old.txt", "1"), ("up/mine.dll", "mine")]);
            let before = all(&f.0);
            put(&s.fresh().unwrap(), &[("t.exe", "2"), ("up/a.dll", "2"), ("y/new.txt", "2")]);
            write_own(&s.journal(), &Journal { old: old.clone(), new: new.clone() }).unwrap();
            let moves = old.iter().map(|n| (f.0.join(n), s.own.join("old").join(n))).chain(new.iter().map(|n| (s.own.join("new").join(n), f.0.join(n))));
            for (from, to) in moves.take(stop) {
                rename(&from, &to).unwrap();
            }
            assert!(s.undo());
            assert_eq!(all(&f.0), before, "stopped after {stop}");
            assert!(!s.undo());
        }
    }

    #[test]
    fn a_file_nobody_recorded_is_never_lost() {
        let f = folder("way");
        let s = Swap::in_folder(&f.0);
        put(&f.0, &[("t.exe", "somebody's")]);
        put(&s.fresh().unwrap(), &[("t.exe", "2")]);
        s.place(None, &Set { version: "2".parse().unwrap(), files: strings(&["t.exe"]) }).unwrap();
        assert_eq!(std::fs::read_to_string(f.0.join(FOLDER).join("old/t.exe")).unwrap(), "somebody's");
        assert_eq!(s.before(), None);
    }
}
