//! Which ports are on the player's PC, where, and what the launcher put there.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use launcher_platform::Places;
use serde::{Deserialize, Serialize};

use crate::version::Version;

/// How a port came to be in the library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Origin {
    /// The launcher put it there.
    Installed,
    /// The player had it already, and it stays where it is.
    Found,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Installed {
    pub folder: PathBuf,
    pub version: Version,
    pub origin: Origin,
    /// The files of the port itself, with `/` between folders. Never the player's own.
    #[serde(default)]
    pub files: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub ports: BTreeMap<String, Installed>,
    /// Installs and updates going on, by port, with their folder. One still here at the next start
    /// broke off.
    pub unfinished: BTreeMap<String, PathBuf>,
    /// The ports whose shaders were all made when they were last asked.
    pub prepared: BTreeSet<String>,
    /// The ports that are kept up to date without asking, and the versions the player went back from, which
    /// aren't installed again by themselves.
    pub automatic: BTreeSet<String>,
    pub declined: BTreeMap<String, Version>,
    /// The copies of games that were gone through and found whole (`whole::mark`).
    pub whole: BTreeMap<String, String>,
    /// Folders of the player's for a second copy of a game's backups.
    pub copies: BTreeMap<String, PathBuf>,
}

pub fn path(places: &Places) -> PathBuf {
    places.own_config.join("library.toml")
}

impl Library {
    pub fn load(places: &Places) -> Library {
        crate::files::read_own(&path(places))
    }

    pub fn save(&self, places: &Places) -> std::io::Result<()> {
        crate::files::write_own(&path(places), self)
    }
}
