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
    First, KnownFolders, Line, SHORTCUT, Unseen, Window, ask, ask_to_close, be_first, cards, computer_name, drives, end_now, errors_noted, failed, free_space, give_memory_back, graphics_cards, hide, keep_awake, known_folders, leave_place, let_in_front, make_shortcut, message_box, monitors, number_pad,
    open_folder, open_url, processes, same_drive, show_file, sign_on, sound_devices, started_programs, steam_folder, system_version, take_from_system, this_thread, unseen, user_name, when_crashed, when_crashed_nothing, when_crashed_quietly, when_crashed_say, where_is,
};

use std::path::{Path, PathBuf};

/// A running program and where it was started from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    pub id: u32,
    pub program: PathBuf,
}

/// A graphics card, as far as the system tells of it without opening its driver.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub name: String,
    /// Which card and which version of its driver, the same at every start until one of them is another.
    pub id: String,
    pub driver: String,
    /// The system's own number for it, until the PC is started anew.
    pub luid: i64,
    /// No card at all, but the system's own drawing with the processor. It needs no driver.
    pub software: bool,
}

/// A monitor, as games name it in their settings.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Monitor {
    /// The system's name for it, such as `\\\\.\\DISPLAY1`.
    pub id: String,
    /// Its own name.
    pub name: String,
    pub main: bool,
    /// The picture it shows now.
    pub now: (u32, u32, u32),
    /// Whether it is set to HDR, where that is known.
    pub hdr: Option<bool>,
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
