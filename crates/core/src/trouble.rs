//! What can go wrong, in the few kinds a player can tell apart. The details go to the log.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// GitHub can't be reached.
    Offline,
    /// GitHub asks to wait. The time it names, in seconds since 1970.
    Busy(Option<i64>),
    /// There is no release the launcher can use.
    NoRelease,
    /// So many bytes are missing on the drive.
    NoSpace(u64),
    /// The download isn't what the port's maker signed.
    NotGenuine,
    /// The download is broken, or holds something it may not.
    BadDownload,
    /// The folder can't be written to.
    CannotWrite,
    /// The game has to be closed first.
    Running,
    /// The folder doesn't hold the port.
    NotThere,
    /// The folder doesn't hold a copy of the game the port can use. What is wrong, in the ports' words.
    Copy(crate::game_files::Said),
    /// The port's program is gone from its folder, while the rest is there. An antivirus program may have taken it.
    ProgramGone(String, std::path::PathBuf),
    /// The game's program didn't start at all.
    CannotStart,
    /// The game stopped by itself with this code.
    Ended(u32),
    /// There is nothing to back up.
    NoSaves,
    /// The folder holds no saves of the game, or only ones that are still encrypted.
    NoSavesThere,
    SavesLocked,
    /// Every place for saves is taken.
    SavesFull,
    /// The folder the saves are in isn't there, as when its drive is unplugged.
    SavesGone(std::path::PathBuf),
    /// Steam writes its list from its own memory, so it has to be closed first.
    SteamOpen,
    /// The backups are there, but their second copy can't be made.
    NoCopy,
    /// That folder can't be used for what it was picked for.
    BadPlace,
    /// It is no trophy key, or not the one of this game's trophies.
    NoKey,
    OtherKey,
    Cancelled,
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}

impl std::error::Error for Trouble {}

/// Turns a failure on the disk into what a player can do about it, and logs the rest.
pub fn disk(what: &str, e: &std::io::Error) -> Trouble {
    log::error!("{what}: {e}");
    if e.kind() == std::io::ErrorKind::StorageFull { Trouble::NoSpace(0) } else { Trouble::CannotWrite }
}
