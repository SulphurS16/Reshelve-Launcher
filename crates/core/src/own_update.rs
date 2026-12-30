//! The launcher's own updates, by the same rules as the ports': its releases on GitHub, signed, checked and put
//! in place in one step, with the version before kept. Windows lets a running program be renamed, so the new
//! one goes in beside the one that runs.
//!
//! A new version has to say that it is up. If it was started by the one before, that one waits for the word
//! and otherwise comes back. If it came at the end of a session, the next start that never got that far is
//! noticed by the one after it, which goes back.

use std::path::{Path, PathBuf};

use launcher_platform::{Places, SYSTEM};

use crate::branding::{ID, NAME, REPOSITORY, release_name, version};
use crate::catalog::{Port, one};
use crate::files::write_whole;
use crate::find;
use crate::library::Installed;
use crate::swap::Swap;

/// The launcher as a port of its own, so its releases are found, checked and put in place like theirs. None
/// without a key to check them with.
pub fn itself(key: &str) -> Option<Port> {
    if key.is_empty() || REPOSITORY.is_empty() {
        return None;
    }
    let program = format!("{ID}{}", std::env::consts::EXE_SUFFIX);
    let release = release_name();
    let text = format!(
        r##"game = {NAME:?}
port = {NAME:?}
repository = {REPOSITORY:?}
[art]
ground = ["#000000", "#000000"]
glow = "#000000"
[release.{SYSTEM}]
tag = "v{{version}}"
zip = "{release}-{{version}}.zip"
signature = "{release}-{{version}}.zip.sig"
public_key = {key:?}
program = {program:?}
version_file = "README.txt"
version_line = "{NAME} {{version}}"
required = [{program:?}, "README.txt", "files.txt"]
players = ["portable.txt", "data/"]
list = "files.txt"
"##
    );
    one(ID, &text)
}

/// The launcher's program, where it was when it started. After an update another version is there.
pub fn program() -> &'static Path {
    static AT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    AT.get_or_init(|| std::env::current_exe().unwrap_or_default())
}

/// The folder the launcher runs from.
fn folder() -> Option<PathBuf> {
    program().parent().map(Path::to_path_buf)
}

/// The launcher as it is installed. None where it didn't come out of a release, as in development.
pub fn installed(port: &Port) -> Option<Installed> {
    let folder = folder()?;
    let list = port.here()?.list.as_ref()?;
    folder.join(list).is_file().then(|| find::look(port, &folder)).flatten().filter(|i| i.version.to_string() == version())
}

fn mark(places: &Places, name: &str) -> PathBuf {
    places.own_cache.join(name)
}

/// The version that was up last.
const UP: &str = "up.txt";
/// A version that has begun to start, and hasn't been up yet.
const TRYING: &str = "trying.txt";
/// One that never came up, so that it doesn't come again by itself.
const FAILED: &str = "failed.txt";

fn says(path: &Path) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|t| t.trim().to_owned())
}

/// Before a new version is started: nothing is up.
pub fn expect(places: &Places) {
    _ = std::fs::remove_file(mark(places, UP));
}

pub fn is_up(places: &Places) -> bool {
    mark(places, UP).is_file()
}

/// The window is there.
pub fn up(places: &Places) {
    if says(&mark(places, UP)).as_deref() != Some(version()) {
        _ = write_whole(&mark(places, UP), version().as_bytes());
    }
    _ = std::fs::remove_file(mark(places, TRYING));
}

/// The change of the launcher's own files.
pub fn swap() -> Option<Swap> {
    Some(Swap::in_folder(&folder()?).of(&program().file_name()?.to_string_lossy()))
}

/// At the very start: a change of version that broke off, such as by a power cut, is undone. Then the program that
/// is there now is given to be started instead, as this one may be the other version's.
pub fn broken_off() -> Option<PathBuf> {
    let swap = swap()?;
    (swap.undo() && !swap.unfinished()).then(|| program().to_path_buf())
}

/// At the very start: whether this version began before and never came up. Then the one before it is put back,
/// and its program is given to be started instead.
pub fn went_wrong(places: &Places) -> Option<PathBuf> {
    if says(&mark(places, UP)).as_deref() == Some(version()) {
        return None;
    }
    if says(&mark(places, TRYING)).as_deref() != Some(version()) {
        _ = write_whole(&mark(places, TRYING), version().as_bytes());
        return None;
    }
    let swap = swap()?;
    if swap.now()?.version.to_string() != version() {
        return None;
    }
    let before = swap.back().ok()?;
    _ = std::fs::remove_file(mark(places, TRYING));
    _ = write_whole(&mark(places, FAILED), version().as_bytes());
    log::warn!("{} never came up, {} is back", version(), before.version);
    Some(program().to_path_buf())
}

/// The version the launcher came back from because it never came up. Said once.
pub fn failed(places: &Places) -> Option<String> {
    let v = says(&mark(places, FAILED))?;
    _ = std::fs::remove_file(mark(places, FAILED));
    Some(v)
}
