//! Shortcuts that start a game through the launcher, so its play time and all the rest still count, and those
//! that open the launcher itself.

use std::io;
use std::path::PathBuf;

use launcher_platform::{Places, SHORTCUT, make_shortcut};

use crate::branding::{ID, NAME};
use crate::catalog::Port;
use crate::files::write_whole;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    Desktop,
    Menu,
}

/// The word the launcher is started with to play a port at once.
pub const PLAY: &str = "--play";

/// What is started: a game, or the launcher itself.
#[derive(Clone, Copy, Debug)]
pub struct Entry<'a> {
    pub id: &'a str,
    /// What it is called on the desktop, in the menu and in Steam.
    pub name: &'a str,
    game: bool,
}

pub const LAUNCHER: Entry = Entry { id: ID, name: NAME, game: false };

impl<'a> From<&'a Port> for Entry<'a> {
    fn from(p: &'a Port) -> Self {
        Entry { id: &p.id, name: &p.game, game: true }
    }
}

impl Entry<'_> {
    /// The words the launcher is started with for it.
    pub fn words(&self) -> String {
        if self.game { format!("{PLAY} {}", self.id) } else { String::new() }
    }
}

fn path(places: &Places, e: Entry, on: On) -> Option<PathBuf> {
    let folder = if on == On::Desktop { &places.desktop } else { &places.start_menu };
    // Some names have signs a file's name can't have.
    let name: String = e.name.chars().filter(|c| !r#"\/:*?"<>|"#.contains(*c)).collect();
    (!SHORTCUT.is_empty()).then(|| folder.join(format!("{name}{SHORTCUT}")))
}

pub fn icon(places: &Places, e: Entry) -> PathBuf {
    places.own_config.join("icons").join(format!("{}.{}", e.id, if cfg!(windows) { "ico" } else { "png" }))
}

/// Has the icon where every shortcut of the same thing takes it from.
pub fn keep_icon(places: &Places, e: Entry, picture: Option<&[u8]>) -> io::Result<PathBuf> {
    let icon = icon(places, e);
    if let Some(p) = picture {
        write_whole(&icon, p)?;
    }
    Ok(icon)
}

pub fn has(places: &Places, e: Entry, on: On) -> bool {
    path(places, e, on).is_some_and(|p| p.is_file())
}

/// Makes a shortcut with its picture, or takes it away.
pub fn set(places: &Places, e: Entry, on: On, there: bool, picture: Option<&[u8]>) -> io::Result<()> {
    let Some(at) = path(places, e, on) else { return Ok(()) };
    if !there {
        return std::fs::remove_file(at).or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) });
    }
    let icon = keep_icon(places, e, picture)?;
    if let Some(f) = at.parent() {
        std::fs::create_dir_all(f)?;
    }
    // Pointed at, a game's one says too that it is the launcher that plays it.
    make_shortcut(&at, crate::own_update::program(), &e.words(), NAME, Some(icon.as_path()).filter(|i| i.is_file()))
}

/// Takes away everything made for a game, or for the launcher.
pub fn remove(places: &Places, e: Entry) {
    if crate::steam::has(places, e)
        && let Err(t) = crate::steam::set(places, e, false, &crate::steam::Art::default(), &icon(places, e))
    {
        log::warn!("{} stays in Steam's list: {t}", e.name);
    }
    for on in [On::Desktop, On::Menu] {
        _ = set(places, e, on, false, None);
    }
    _ = std::fs::remove_file(icon(places, e));
}

/// Where a second start of the launcher leaves the port it was started for, for the first one.
fn wish(places: &Places) -> PathBuf {
    places.own_cache.join("play.txt")
}

pub fn leave_wish(places: &Places, id: &str) {
    _ = write_whole(&wish(places), id.as_bytes());
}

pub fn take_wish(places: &Places) -> Option<String> {
    let id = std::fs::read_to_string(wish(places)).ok()?;
    _ = std::fs::remove_file(wish(places));
    Some(id)
}
