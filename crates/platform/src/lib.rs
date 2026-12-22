//! Everything that differs by system, behind one interface. The rest of the launcher never asks which
//! system it runs on: a new system needs its own version of this crate's inner module and a build.

mod places;
pub use places::{Places, STAMP_NAMES};

#[cfg(windows)]
#[path = "windows.rs"]
mod sys;

#[cfg(not(windows))]
#[path = "unix.rs"]
mod sys;

pub use sys::{
    First, KnownFolders, Window, ask_to_close, be_first, computer_name, drives, free_space, hide, known_folders, message_box, monitors, open_folder, open_url, processes, same_drive, sound_devices,
    started_programs, user_name,
};

use std::path::{Path, PathBuf};

/// A running program and where it was started from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    pub id: u32,
    pub program: PathBuf,
}

/// A monitor, as games name it in their settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    /// The system's name for it, such as `\\\\.\\DISPLAY1`.
    pub id: String,
    /// Its own name.
    pub name: String,
    pub main: bool,
    /// Width, height and refresh rate of every picture it can show, the largest first.
    pub modes: Vec<(u32, u32, u32)>,
}

/// The system this build runs on, as the catalog names it.
pub const SYSTEM: &str = if cfg!(windows) {
    "windows"
} else if cfg!(target_os = "macos") {
    "macos"
} else {
    "linux"
};

/// The programs running from inside a folder.
pub fn processes_in(folder: &Path) -> Vec<Process> {
    let folder = plain(folder);
    processes().into_iter().filter(|p| plain(&p.program).starts_with(&folder)).collect()
}

/// A path as it is compared: no `\\?\` in front, and on Windows without regard to case.
pub fn plain(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    let text = text.strip_prefix(r"\\?\").unwrap_or(&text);
    if cfg!(windows) { PathBuf::from(text.to_lowercase()) } else { PathBuf::from(text) }
}
