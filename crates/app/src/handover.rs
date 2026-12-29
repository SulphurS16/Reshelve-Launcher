//! Starts the version of the launcher that has just been put in place, and stays until that one is up.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use launcher_core::own_update;
use launcher_core::platform::{First, Places};
use launcher_core::shortcuts::PLAY;

/// Tells the new one that this one still has to go.
pub const UPDATED: &str = "--updated";
const LONGEST: Duration = Duration::from_secs(30);

/// Says whether it is up. If it isn't in time, it is ended.
pub fn start_other(places: &Places, first: &First) -> bool {
    own_update::expect(places);
    first.leave();
    let mut child = match Command::new(own_update::program()).args(words(places)).arg(UPDATED).spawn() {
        Ok(c) => c,
        Err(e) => {
            log::error!("the new version can't be started: {e}");
            return false;
        }
    };
    launcher_core::platform::let_in_front(child.id());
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

/// What this one was started with, but for what was only meant for it.
pub fn words(places: &Places) -> Vec<OsString> {
    let mut out = Vec::new();
    let mut all = std::env::args_os().skip(1);
    while let Some(w) = all.next() {
        match w.to_str() {
            Some(UPDATED) => {}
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
