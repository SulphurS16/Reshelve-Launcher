//! The system's own window for choosing a folder. A scripted run never opens it: its answer comes
//! from the script.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The answer a script has ready.
pub static READY: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn folder(start: &Path) -> Option<PathBuf> {
    if crate::scripted() {
        return READY.lock().unwrap().take();
    }
    let start = start.ancestors().find(|p| p.is_dir());
    let mut d = rfd::FileDialog::new();
    if let Some(s) = start {
        d = d.set_directory(s);
    }
    d.pick_folder()
}
