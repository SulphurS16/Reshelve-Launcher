//! Starts another launcher in the place of this one: the version that has just been put in place, or this same one
//! once more after something went wrong with the window.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use launcher_core::graphics::{CRASHED, Notes};
use launcher_core::own_update;
use launcher_core::platform::{self, First, Places};
use launcher_core::shortcuts::PLAY;

use crate::graphics::DRAWN;

/// Tells the new one that this one still has to go.
pub const UPDATED: &str = "--updated";
/// The same after something went wrong, with how often that was so far behind it. The second word is for when nobody was
/// looking at the window, so the new one stays behind the others.
pub const ANEW: [&str; 2] = ["--anew", "--anew-quietly"];
/// How often the launcher came back by itself so far. After a while with a window it counts from the start again.
pub static TIMES: AtomicU32 = AtomicU32::new(0);
/// After so many times it only says why.
pub const ENOUGH: u32 = 4;
/// What a launcher ends with that another one took over from.
pub const TAKEN_OVER: u8 = 75;
const LONGEST: Duration = Duration::from_secs(30);

/// Starts the version that has just been put in place. Says whether it is up. If it isn't in time, it is ended.
pub fn start_other(places: &Places, first: &First) -> bool {
    own_update::expect(places);
    first.leave();
    let mut child = match start(places, vec![UPDATED.into()]) {
        Ok(c) => c,
        Err(e) => {
            log::error!("the new version can't be started: {e}");
            return false;
        }
    };
    let since = Instant::now();
    loop {
        if own_update::is_up(places) {
            log::info!("the new version is up");
            return true;
        }
        let gone = !matches!(child.try_wait(), Ok(None));
        if gone || since.elapsed() > LONGEST {
            log::error!("the new version {}", if gone { "ended at once" } else { "doesn't come up" });
            _ = child.kill();
            _ = child.wait();
            return false;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn start(places: &Places, how: Vec<OsString>) -> std::io::Result<Child> {
    let child = Command::new(own_update::program()).args(words(places)).args(how).spawn()?;
    platform::let_in_front(child.id());
    Ok(child)
}

/// The words for one that comes after this one. `aside`: nobody is looking at this one.
fn anew(aside: bool) -> Vec<OsString> {
    vec![ANEW[usize::from(aside)].into(), (TIMES.load(Ordering::Relaxed) + 1).to_string().into()]
}

/// Whether another launcher takes over when this one can't go on. A new version that hasn't shown its window yet only
/// ends. The one before it is still there, waits for it and goes on instead.
pub fn may_come_back() -> bool {
    DRAWN.load(Ordering::Relaxed) || !std::env::args_os().any(|w| w == UPDATED)
}

/// Starts this same version once more, and doesn't wait for it.
pub fn come_back(places: &Places, aside: bool) -> std::io::Result<()> {
    // It mustn't wait for this one either, which may be stuck where the system can't end it.
    platform::leave_place();
    start(places, anew(aside)).map(|_| ())
}

/// Gets ready for a crash, such as in the graphics driver. The log and the notes about the cards say where it was, and
/// another launcher takes over if one may.
pub fn when_crashed(places: &Places, notes: &Notes) {
    let log = launcher_core::log::path(places);
    let files = [(log.as_path(), "[ crashed] E {what}"), (notes.path(), CRASHED), (log.as_path(), "[ crashed] E {what} < {calls}")];
    let files = files.into_iter().filter_map(|(p, line)| Some((std::fs::File::options().append(true).create(true).open(p).ok()?, line.to_owned())));
    let words = [false, true].map(|aside| [words(places), anew(aside)].concat());
    platform::when_crashed(files.collect(), may_come_back().then(|| (own_update::program(), words, TAKEN_OVER.into())));
}

/// What this one was started with, but for what was only meant for it.
fn words(places: &Places) -> Vec<OsString> {
    let mut out = Vec::new();
    let mut all = std::env::args_os().skip(1);
    // Without a window this one did nothing yet, and the other one does it all.
    let begun = DRAWN.load(Ordering::Relaxed);
    while let Some(w) = all.next() {
        match w.to_str() {
            Some(UPDATED) => {}
            Some(w) if ANEW.contains(&w) => _ = all.next(),
            _ if !begun => out.push(w),
            Some(PLAY) => _ = all.next(),
            // A test run's script belongs to this one. The other one only comes up and goes.
            Some("--script") => {
                let empty: PathBuf = places.own_cache.join("other.run");
                _ = all.next();
                _ = std::fs::write(&empty, "");
                out.extend([w, empty.into()]);
            }
            Some("--out") => {
                let folder: PathBuf = all.next().map(PathBuf::from).unwrap_or_default().join("other");
                out.extend([w, folder.into()]);
            }
            _ => out.push(w),
        }
    }
    out
}
