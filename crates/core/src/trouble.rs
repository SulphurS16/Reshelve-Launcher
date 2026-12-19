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
