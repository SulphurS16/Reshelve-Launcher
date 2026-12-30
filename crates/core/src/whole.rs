//! Whether every file of a player's copy is there, for a game that has a list of them itself. A copy can lose
//! files on its way without a word, most of all where the folder's path is too long for Windows. Such a game
//! starts and ends in the middle of playing.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use crate::catalog::FileList;
use crate::game_files::Files;

/// What a copy lacks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lacking {
    pub files: usize,
    /// One of them.
    pub first: String,
    /// Most of them would have a path longer than Windows allows, which is why they never got there.
    pub too_long: bool,
}

impl Lacking {
    /// What the player is told, in the words of the ports' own launchers.
    pub fn said(&self, copy: &Path) -> Vec<String> {
        let what = if self.files == 1 { format!("{} is missing.", self.first) } else { format!("{} files are missing.", self.files) };
        // Somewhere short on the same drive.
        let drive = copy.to_str().filter(|p| p.as_bytes().get(1) == Some(&b':')).map_or("C", |p| &p[..1]);
        let how = if self.too_long { format!("The folder's path is too long. Copy the game again to a short one, such as {drive}:\\Games.") } else { "Copy the game again.".to_owned() };
        vec![what, how]
    }
}

/// The names in the list. Each stands behind `$/` and ends with a zero, whatever is before it.
fn names(list: &[u8]) -> BTreeSet<&str> {
    let name = |part: &'_ [u8]| -> Option<(usize, usize)> {
        let at = part.windows(2).rposition(|w| w == b"$/")? + 2;
        (at < part.len() && part[at..].iter().all(|b| (0x20..0x7f).contains(b))).then_some((at, part.len()))
    };
    // What is behind the last zero has no end and is no name.
    let parts = list.split(|b| *b == 0).rev().skip(1);
    parts.filter_map(|p| name(p).and_then(|(a, b)| std::str::from_utf8(&p[a..b]).ok())).collect()
}

/// The files with something in them in a folder, in small letters.
fn there(folder: &Path) -> HashSet<String> {
    let all = std::fs::read_dir(folder).into_iter().flatten().flatten();
    // A link says nothing of what it leads to.
    let filled = |e: &std::fs::DirEntry| e.metadata().is_ok_and(|m| m.is_file() && m.len() > 0) || std::fs::metadata(e.path()).is_ok_and(|m| m.is_file() && m.len() > 0);
    all.filter(filled).map(|e| e.file_name().to_string_lossy().to_lowercase()).collect()
}

/// Goes through a copy. None when nothing is missing.
pub fn lacking(list: &FileList, files: &mut Files, cancel: &AtomicBool) -> io::Result<Option<Lacking>> {
    let Some(size) = files.size(&list.file) else { return Ok(Some(Lacking { files: 1, first: list.file.clone(), too_long: false })) };
    let text = files.read(&list.file, 0, size as usize)?;
    let all = names(&text);
    let folders: Vec<PathBuf> = if let Files::Folders(f) = files { f.clone() } else { Vec::new() };
    let gone: Vec<&str> = if folders.is_empty() {
        all.iter().copied().filter(|n| files.size(n).unwrap_or(0) == 0).collect()
    } else {
        // Folder by folder, which is much sooner done than asking for each file.
        let mut by_folder: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for n in &all {
            by_folder.entry(n.rsplit_once('/').map_or("", |(d, _)| d)).or_default().push(n);
        }
        let by_folder: Vec<(&str, Vec<&str>)> = by_folder.into_iter().collect();
        let (next, gone) = (AtomicUsize::new(0), Mutex::new(Vec::new()));
        std::thread::scope(|threads| {
            for _ in 0..4 {
                threads.spawn(|| {
                    while !cancel.load(Ordering::Relaxed)
                        && let Some((folder, names)) = by_folder.get(next.fetch_add(1, Ordering::Relaxed))
                    {
                        let here: Vec<HashSet<String>> = folders.iter().map(|f| there(&f.join(folder))).collect();
                        let left = names.iter().filter(|n| {
                            let file = n.rsplit('/').next().unwrap_or(n).to_lowercase();
                            !here.iter().any(|h| h.contains(&file))
                        });
                        gone.lock().unwrap().extend(left.copied());
                    }
                });
            }
        });
        gone.into_inner().unwrap()
    };
    if cancel.load(Ordering::Relaxed) {
        return Err(io::ErrorKind::Interrupted.into());
    }
    /// The longest path most programs can write.
    const LONGEST: usize = 259;
    let long = |n: &&&str| folders.iter().any(|f| f.to_string_lossy().encode_utf16().count() + 1 + n.len() > LONGEST);
    // The one file many copies have lost has the longest path of all, and nobody misses it.
    let gone = without_shadows(list, &all, gone);
    let too_long = cfg!(windows) && gone.iter().filter(long).count() * 2 > gone.len();
    let mut gone: Vec<&str> = if too_long { gone } else { without_other_voices(list, &all, gone) };
    gone.sort_unstable();
    Ok(gone.first().map(|f| Lacking { files: gone.len(), first: (*f).to_owned(), too_long }))
}

/// Leaves out the voices of languages the copy has nothing of. A console holds only those its player wanted.
fn without_other_voices<'a>(list: &FileList, all: &BTreeSet<&'a str>, gone: Vec<&'a str>) -> Vec<&'a str> {
    let Some(voices) = &list.voices else { return gone };
    let language = |n: &'a str| n.strip_prefix(voices.as_str())?.split_once('/').map(|(l, _)| l);
    let count = |names: &mut dyn Iterator<Item = &'a str>| {
        let mut m: BTreeMap<&str, usize> = BTreeMap::new();
        for l in names.filter_map(language) {
            *m.entry(l).or_default() += 1;
        }
        m
    };
    let (whole, lost) = (count(&mut all.iter().copied()), count(&mut gone.iter().copied()));
    let none: HashSet<&str> = whole.iter().filter(|(l, n)| lost.get(*l) == Some(n)).map(|(l, _)| *l).collect();
    // One language has to be there.
    if none.len() == whole.len() {
        return gone;
    }
    gone.into_iter().filter(|n| language(n).is_none_or(|l| !none.contains(l))).collect()
}

/// The shape a marked one is made of: `wall.cmsh` for `wall_d97b4a9f.cmsh`.
fn unmarked(name: &str) -> Option<String> {
    let (stem, ending) = name.rsplit_once('.')?;
    let (shape, mark) = stem.rsplit_once('_')?;
    (mark.len() == 8 && mark.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))).then(|| format!("{shape}.{ending}"))
}

/// Leaves out shapes that only cast a shadow, where the one each is made of is there. Many copies have lost one
/// such file, the one with the longest path of them all, and play as well without it.
fn without_shadows<'a>(list: &FileList, all: &BTreeSet<&'a str>, gone: Vec<&'a str>) -> Vec<&'a str> {
    let Some(word) = &list.shadows else { return gone };
    let lost: HashSet<&str> = gone.iter().copied().collect();
    let there = |n: &str| all.contains(n) && !lost.contains(n);
    gone.iter().copied().filter(|n| !(n.contains(word.as_str()) && unmarked(n).is_some_and(|o| there(&o)))).collect()
}

/// What tells one copy from another, so that one found whole isn't gone through again.
pub fn mark(list: &FileList, copy: &Path) -> Option<String> {
    let at = if copy.is_dir() { crate::game_files::parts(copy).into_iter().map(|f| f.join(&list.file)).find(|f| f.is_file())? } else { copy.to_path_buf() };
    let m = std::fs::metadata(&at).ok()?;
    let when = m.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some(format!("{} {} {when}", copy.display(), m.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(root: &Path, names: &[&str], with: &[u8]) {
        for n in names {
            let p = root.join(n);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, with).unwrap();
        }
    }

    #[test]
    fn what_a_copy_lacks_is_found() {
        let root = std::env::temp_dir().join(format!("launcher-whole-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&root);
        let (game, update) = (root.join("game"), root.join("update"));
        let list = FileList { file: "work/list".into(), voices: Some("voices/".into()), shadows: Some("_shade_".into()) };
        let all = ["top.txt", "ui/a.x", "ui/B.x", "voices/en/1", "voices/en/2", "voices/fr/1", "voices/fr/2"];
        // Numbers stand before the names, some of which look like the beginning of one.
        let mut text = vec![4, 0, b'$', b'/', 1, 0];
        for n in all {
            text.extend([&[9, b'$'][..], b"$/", n.as_bytes(), b"\0"].concat());
        }
        text.extend(b"$/not ended");
        assert_eq!(names(&text), BTreeSet::from(all));
        let look = |folders: &[&PathBuf]| lacking(&list, &mut Files::Folders(folders.iter().map(|f| (*f).clone()).collect()), &AtomicBool::new(false)).unwrap();
        put(&game, &["ui/a.x", "voices/en/1", "voices/en/2"], b"x");
        assert_eq!(look(&[&game]).unwrap().first, "work/list", "without its list a copy can't be used either");
        put(&update, &["work/list"], &text);
        // Two are gone. The French voices were never there and don't count.
        assert_eq!(look(&[&update, &game]), Some(Lacking { files: 2, first: "top.txt".into(), too_long: false }));
        put(&update, &["top.txt", "ui/b.x"], b"x");
        assert_eq!(look(&[&update, &game]), None);
        // An empty file is a copy cut short, and half a language is one too.
        put(&game, &["ui/a.x"], b"");
        put(&game, &["voices/fr/1"], b"x");
        assert_eq!(look(&[&update, &game]).unwrap().files, 2);
        assert_eq!(Lacking { files: 2, first: String::new(), too_long: true }.said(Path::new("D:/x"))[1], "The folder's path is too long. Copy the game again to a short one, such as D:\\Games.");
        assert!(mark(&list, &update).unwrap().contains("update"));
        _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_shadow_nobody_misses_is_not_missing() {
        assert_eq!(unmarked("a/wall_shade_d97b4a9f.cmsh").as_deref(), Some("a/wall_shade.cmsh"));
        assert_eq!([unmarked("a/wall_shade.cmsh"), unmarked("a/wall_D97B4A9F.cmsh"), unmarked("a/wall_basement.cmsh"), unmarked("wall")], [None, None, None, None]);
        let list = FileList { file: String::new(), voices: None, shadows: Some("_shade_".into()) };
        let (shadow, seen) = ("a/wall_shade_d97b4a9f.cmsh", "a/wall_950cdca5.cmsh");
        let all = BTreeSet::from([shadow, seen, "a/wall_shade.cmsh", "a/wall.cmsh"]);
        assert!(without_shadows(&list, &all, vec![shadow]).is_empty());
        // One that is seen has lost its colours, and a shadow without the shape it is made of is gone for good.
        assert_eq!(without_shadows(&list, &all, vec![seen]), [seen]);
        assert_eq!(without_shadows(&list, &all, vec![shadow, "a/wall_shade.cmsh"]), [shadow, "a/wall_shade.cmsh"]);
    }

    /// Its path is the longest of all, so in a long folder it is the only one that is too long.
    #[test]
    #[cfg(windows)]
    fn nobody_misses_it_in_a_long_folder_either() {
        let root = std::env::temp_dir().join(format!("launcher-shadow-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&root);
        let game = root.join("g".repeat(120));
        let list = FileList { file: "work/list".into(), voices: None, shadows: Some("_shade_".into()) };
        let (shadow, shape) = (format!("a/{}_shade_d97b4a9f.cmsh", "w".repeat(150)), format!("a/{}_shade.cmsh", "w".repeat(150)));
        put(&game, &["work/list"], format!("$/{shadow}\0$/{shape}\0").as_bytes());
        let look = || lacking(&list, &mut Files::Folders(vec![game.clone()]), &AtomicBool::new(false)).unwrap();
        assert!(look().is_some_and(|l| l.too_long && l.files == 2));
        put(&game, &[&shape], b"x");
        assert_eq!(look(), None);
        _ = std::fs::remove_dir_all(&root);
    }

    /// The player's own copy, `GAME`. Only reads.
    #[test]
    #[ignore = "wants a real copy of the game"]
    fn a_real_copy_is_whole() {
        let port = crate::catalog::load().into_iter().find(|p| p.id == "regaliant").unwrap();
        let list = port.game_files.unwrap().rules.unwrap().list.unwrap();
        let since = std::time::Instant::now();
        let found = lacking(&list, &mut Files::open(Path::new(&std::env::var("GAME").unwrap())).unwrap(), &AtomicBool::new(false)).unwrap();
        println!("{found:?} in {:?}", since.elapsed());
        assert_eq!(found, None);
    }
}
