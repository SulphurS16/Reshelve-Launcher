//! Notes a port leaves while the graphics driver is at something that may end its program, such as the start
//! of DLSS or a large shader. The next start goes around what the last one ended in. Whoever ends the program
//! takes its notes back, because then it wasn't the driver, and the player can have DLSS tried again.

use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::catalog::Port;
use crate::install::Where;
use crate::package::fits;

/// How a program's end looks that came from outside, by its codes: Windows' task manager, its console closed, and
/// the end of the session.
const FROM_OUTSIDE: [u32; 3] = [1, 0xC000_013A, 0x4001_0004];

pub fn from_outside(code: u32) -> bool {
    FROM_OUTSIDE.contains(&code)
}

/// The notes of a pattern that are there. One a program still holds is at work and no note yet.
fn found(pattern: &str, at: &Where) -> Vec<PathBuf> {
    let whole = pattern.replace("{player}", &at.player.to_string_lossy()).replace("{cache}", &at.cache.to_string_lossy());
    let Some((folder, name)) = whole.rsplit_once('/') else { return Vec::new() };
    let folder = Path::new(folder);
    let all = std::fs::read_dir(folder).into_iter().flatten().flatten().filter(|e| fits(name, &e.file_name().to_string_lossy())).map(|e| e.path());
    all.filter(|p| p.is_file() && !held(p)).collect()
}

fn held(note: &Path) -> bool {
    File::options().read(true).write(true).open(note).map_or(true, |f| matches!(f.try_lock(), Err(TryLockError::WouldBlock)))
}

fn take_away(note: &Path) {
    log::info!("the note {} goes", note.file_name().unwrap_or_default().to_string_lossy());
    _ = std::fs::remove_file(note);
}

/// Whether DLSS couldn't start the last time.
pub fn dlss_failed(port: &Port, at: &Where) -> bool {
    port.notes.iter().flat_map(|n| &n.dlss_failed).any(|p| !found(p, at).is_empty())
}

/// The next start tries DLSS as if nothing had been.
pub fn try_dlss_again(port: &Port, at: &Where) {
    port.notes.iter().flat_map(|n| n.dlss_failed.iter().chain(&n.dlss_tried)).flat_map(|p| found(p, at)).for_each(|p| take_away(&p));
}

/// The port's program was ended by somebody: what the driver was at just then isn't what ended it, unless it hung.
pub fn ended_by_somebody(port: &Port, at: &Where) {
    for (pattern, hangs) in port.notes.iter().flat_map(|n| &n.at_work) {
        for note in found(pattern, at) {
            let age = note.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).unwrap_or_default();
            if age < Duration::from_secs(*hangs) {
                take_away(&note);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_go_when_somebody_ended_the_program_and_when_dlss_is_chosen_again() {
        let root = std::env::temp_dir().join(format!("launcher-notes-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&root);
        let at = Where { player: root.join("player"), cache: root.join("cache"), logs: None, saves: None };
        let port = |id: &str| crate::catalog::load().into_iter().find(|p| p.id == id).unwrap();
        let put = |name: &str| {
            let p = at.cache.join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, "1").unwrap();
            p
        };
        let old = |p: &Path, seconds: u64| File::options().write(true).open(p).unwrap().set_modified(std::time::SystemTime::now() - Duration::from_secs(seconds)).unwrap();

        // Each port's own names, as its program writes them.
        let sotc = port("sotc");
        let (trial, ended, lacks) = (put("native-upscaler-trial-dlss.txt"), put("native-upscaler-ended-dlss.txt"), put("native-upscaler-lacks-dlss.txt"));
        let (now, kept) = (put("native-binaries.now"), put("native-binaries.bin"));
        assert!(dlss_failed(&sotc, &at));
        ended_by_somebody(&sotc, &at);
        assert!(!trial.exists() && !now.exists() && kept.exists() && ended.exists() && lacks.exists());
        // One that hangs is what whoever ended it had enough of.
        for (n, seconds) in [("native-upscaler-trial-dlss.txt", 40), ("native-binaries.now", 700)] {
            old(&put(n), seconds);
        }
        ended_by_somebody(&sotc, &at);
        assert!(trial.exists() && now.exists());
        try_dlss_again(&sotc, &at);
        assert!(!dlss_failed(&sotc, &at) && !trial.exists() && !ended.exists() && now.exists() && kept.exists());

        // One that a program still holds isn't touched and says nothing.
        let tlg = port("tlg");
        let note = put("dlss/77.now");
        let program = File::options().write(true).open(&note).unwrap();
        program.lock().unwrap();
        assert!(!dlss_failed(&tlg, &at));
        ended_by_somebody(&tlg, &at);
        assert!(note.exists());
        drop(program);
        assert!(dlss_failed(&tlg, &at));
        try_dlss_again(&tlg, &at);
        assert!(!note.exists() && !dlss_failed(&tlg, &at));

        for (id, note) in [("regaliant", "shaders/made/pipelines.now"), ("iss", "programs/pipelines.now"), ("ifl", "programs/driver.now"), ("tlg", "driver.now")] {
            let p = put(note);
            ended_by_somebody(&port(id), &at);
            assert!(!p.exists(), "{id}");
        }
        assert!(from_outside(1) && from_outside(0xC000_013A) && !from_outside(0) && !from_outside(0xC000_0005));
        _ = std::fs::remove_dir_all(&root);
    }
}
