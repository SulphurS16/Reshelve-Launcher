//! Where a port's saves are and were, for a port that notes that in files of its own (Regaliant since 0.3.3). The
//! launcher writes them as the port does. So the port finds its saves where the launcher took them, and when it goes
//! back to a folder it knows what it once left there for the older state it is.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use launcher_platform::plain;
use sha2::{Digest, Sha256};

use crate::catalog::{Noted, Port};
use crate::files::write_whole;
use crate::install::{Where, first_line};

/// The folder of the player's own that the port has noted, whether it is the one in use or not.
pub fn own(n: &Noted, player: &Path) -> Option<PathBuf> {
    first_line(&player.join(&n.file)).map(PathBuf::from).filter(|p| p.is_absolute())
}

/// What is noted for the port's usual folder is where that was then. A portable copy that was moved has it where it is
/// now, which its last two names tell, unless the player chose such a folder themselves.
pub fn at_home(n: Option<&Noted>, player: &Path, usual: &Path, at: &Path) -> bool {
    let names = |p: &Path| p.components().rev().take(2).map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect::<Vec<_>>();
    names(at) == names(usual) && n.and_then(|n| own(n, player)).is_none_or(|o| plain(&o) != plain(at))
}

/// The folders the saves were in before, each with what lay in it as it was left. Nothing of that, where the saves in
/// use didn't come from there.
pub fn before(n: &Noted, player: &Path, usual: &Path) -> Vec<(String, PathBuf)> {
    let text = std::fs::read_to_string(player.join(&n.before)).unwrap_or_default();
    let all = text.lines().filter_map(|l| l.split_once('\t')).map(|(what, at)| (what.to_owned(), PathBuf::from(at.trim())));
    all.map(|(what, at)| if at_home(Some(n), player, usual, &at) { (what, usual.to_path_buf()) } else { (what, at) }).collect()
}

fn names(folder: &Path) -> Vec<(String, PathBuf)> {
    let mut all: Vec<_> = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|e| (e.file_name().to_string_lossy().into_owned(), e.path())).collect();
    all.sort();
    all
}

/// The port's saves in a folder, by their way from there, as the port counts them: `<player>/<release>/<save>` and what
/// lies beside the saves. What was never written to its end isn't one.
fn saves_in(folder: &Path) -> io::Result<BTreeMap<PathBuf, PathBuf>> {
    fn into(at: &Path, way: &Path, all: &mut BTreeMap<PathBuf, PathBuf>) -> io::Result<()> {
        for e in std::fs::read_dir(at)? {
            let e = e?;
            let name = e.file_name().to_string_lossy().into_owned();
            let to = way.join(&name);
            if e.file_type()?.is_dir() {
                if at.file_name().is_some_and(|n| n == ".staging") && !at.join(format!("{name}.whole")).exists() {
                    continue;
                }
                into(&e.path(), &to, all)?;
            } else if ![".coming", ".new", ".tmp"].iter().any(|end| name.ends_with(end)) {
                all.insert(to, e.path());
            }
        }
        Ok(())
    }
    let player = |n: &str| !n.is_empty() && n.len() <= 10 && n.bytes().all(|b| b.is_ascii_digit());
    let release = |n: &str| n.len() == 9 && n.bytes().take(4).all(|b| b.is_ascii_uppercase()) && n.bytes().skip(4).all(|b| b.is_ascii_digit());
    let save = |n: &str| n.strip_prefix("sdimg_").unwrap_or(n).starts_with("SAVEDATA") || n == ".staging" || n == "sdmemory";
    let mut all = BTreeMap::new();
    for (user, at) in names(folder).into_iter().filter(|(n, p)| player(n) && p.is_dir()) {
        for (title, at) in names(&at).into_iter().filter(|(n, p)| release(n) && p.is_dir()) {
            let way = Path::new(&user).join(title);
            for (name, p) in names(&at) {
                if p.is_file() {
                    all.insert(way.join(name), p);
                } else if save(&name) && p.is_dir() {
                    into(&p, &way.join(name), &mut all)?;
                }
            }
        }
    }
    Ok(all)
}

/// What the saves in a folder are, in one number, as the port has it.
fn what(folder: &Path) -> io::Result<String> {
    let mut sum = Sha256::new();
    for (way, at) in saves_in(folder)? {
        let bytes = std::fs::read(&at)?;
        let way: Vec<String> = way.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        sum.update(format!("{}\n{}\n", way.join("/"), bytes.len()));
        sum.update(&bytes);
    }
    Ok(sum.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Notes the folder the player chose, before it is in use, so that it is never in use without being known as theirs.
/// Gives what undoes it.
pub fn choose(n: &Noted, player: &Path, to: &Path) -> io::Result<impl FnOnce() + use<>> {
    let file = player.join(&n.file);
    let old = std::fs::read(&file).ok();
    write_whole(&file, format!("{}\n", to.display()).as_bytes())?;
    Ok(move || {
        _ = match old {
            Some(b) => write_whole(&file, &b),
            None => std::fs::remove_file(&file),
        };
    })
}

/// Notes that the saves were in `from` and are in `to` now. `along`: those of `from` are the ones in use there.
pub fn moved(port: &Port, at: &Where, from: &Path, to: &Path, along: bool) -> io::Result<()> {
    let keeps = port.keeps().ok_or(io::ErrorKind::NotFound)?;
    let (n, used) = keeps.saves_setting.as_ref().and_then(|s| s.noted.as_ref()).zip(keeps.saves_file.as_ref()).ok_or(io::ErrorKind::NotFound)?;
    if from.is_dir() && plain(from) != plain(to) {
        let usual = at.player.join(port.saves.as_ref().map_or("", |s| &s.folder));
        let mut all = before(n, &at.player, &usual);
        all.retain(|(_, f)| plain(f) != plain(from));
        let some = saves_in(from)?.keys().any(|f| f.file_name().is_some_and(|n| n == "USR-DATA"));
        let goes_on = along || !some || what(from)? == what(to)?;
        all.push((if goes_on { what(from)? } else { String::new() }, from.to_path_buf()));
        if !goes_on {
            all.iter_mut().for_each(|(what, _)| what.clear());
        }
        let text: String = all.iter().map(|(what, f)| format!("{what}\t{}\n", f.display())).collect();
        write_whole(&at.player.join(&n.before), text.as_bytes())?;
    }
    write_whole(&at.player.join(used), format!("{}\n", to.display()).as_bytes())
}
