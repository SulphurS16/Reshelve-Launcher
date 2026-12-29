//! Choosing a folder: in the system's own window, or by controller and on a big screen in one of the
//! launcher's own, because the system's can't be used from there. A scripted run never opens the system's:
//! its answer comes from the script.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::app::App;

/// The answer a script has ready.
pub static READY: Mutex<Option<PathBuf>> = Mutex::new(None);

/// What is done with the folder.
pub type Then = Box<dyn FnOnce(&mut App, PathBuf)>;

/// The launcher's own window for it.
pub struct Browser {
    /// The folder that is open. None: the drives and the player's own folders.
    pub at: Option<PathBuf>,
    pub inside: Vec<PathBuf>,
    /// Its first line takes the controller once.
    pub fresh: bool,
    pub then: Then,
}

impl Browser {
    pub fn open(&mut self, app: &App, at: Option<PathBuf>) {
        self.inside = match &at {
            Some(f) => {
                let folders = std::fs::read_dir(f).into_iter().flatten().flatten().filter(|e| e.path().is_dir());
                let mut all: Vec<PathBuf> = folders.map(|e| e.path()).filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(['.', '$']))).collect();
                all.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
                all
            }
            None => {
                let p = &app.places;
                let own = [&p.home, &p.downloads, &p.documents, &p.desktop].into_iter().cloned();
                p.drives.iter().cloned().chain(own).filter(|f| f.is_dir()).collect()
            }
        };
        (self.at, self.fresh) = (at, true);
    }
}

/// Asks for a folder, beginning at one, and goes on with it.
pub fn folder(app: &mut App, start: &Path, then: impl FnOnce(&mut App, PathBuf) + 'static) {
    if crate::scripted()
        && let Some(answer) = READY.lock().unwrap().take()
    {
        return then(app, answer);
    }
    let start = start.ancestors().find(|p| p.is_dir());
    if app.pad || app.big {
        let mut b = Browser { at: None, inside: Vec::new(), fresh: true, then: Box::new(then) };
        b.open(app, start.map(Path::to_path_buf));
        app.browser = Some(b);
        return;
    }
    if crate::scripted() {
        return;
    }
    let mut d = rfd::FileDialog::new();
    if let Some(s) = start {
        d = d.set_directory(s);
    }
    if let Some(f) = d.pick_folder() {
        then(app, f);
    }
}
