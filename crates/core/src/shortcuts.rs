//! Shortcuts that start a game through the launcher, so its play time and all the rest still count.

use std::io;
use std::path::PathBuf;

use launcher_platform::{Places, SHORTCUT, make_shortcut};

use crate::catalog::Port;
use crate::files::write_whole;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum On {
    Desktop,
    Menu,
}

/// The word the launcher is started with to play a port at once.
pub const PLAY: &str = "--play";

fn path(places: &Places, port: &Port, on: On) -> Option<PathBuf> {
    let folder = if on == On::Desktop { &places.desktop } else { &places.start_menu };
    // Some names have signs a file's name can't have.
    let name: String = port.game.chars().filter(|c| !r#"\/:*?"<>|"#.contains(*c)).collect();
    (!SHORTCUT.is_empty()).then(|| folder.join(format!("{name}{SHORTCUT}")))
}

pub fn icon(places: &Places, port: &Port) -> PathBuf {
    places.own_config.join("icons").join(format!("{}.{}", port.id, if cfg!(windows) { "ico" } else { "png" }))
}

/// Has the icon where every shortcut of a port takes it from.
pub fn keep_icon(places: &Places, port: &Port, picture: Option<&[u8]>) -> io::Result<PathBuf> {
    let icon = icon(places, port);
    if let Some(p) = picture {
        write_whole(&icon, p)?;
    }
    Ok(icon)
}

pub fn has(places: &Places, port: &Port, on: On) -> bool {
    path(places, port, on).is_some_and(|p| p.is_file())
}

/// Makes a shortcut with the port's picture, or takes it away.
pub fn set(places: &Places, port: &Port, on: On, there: bool, picture: Option<&[u8]>) -> io::Result<()> {
    let Some(at) = path(places, port, on) else { return Ok(()) };
    if !there {
        return std::fs::remove_file(at).or_else(|e| if e.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(e) });
    }
    let icon = keep_icon(places, port, picture)?;
    if let Some(f) = at.parent() {
        std::fs::create_dir_all(f)?;
    }
    make_shortcut(&at, crate::own_update::program(), &format!("{PLAY} {}", port.id), Some(icon.as_path()).filter(|i| i.is_file()))
}

/// Takes away everything made for a port.
pub fn remove(places: &Places, port: &Port) {
    if crate::steam::has(places, port)
        && let Err(t) = crate::steam::set(places, port, false, &crate::steam::Art::default(), &icon(places, port))
    {
        log::warn!("{} stays in Steam's list: {t}", port.game);
    }
    for on in [On::Desktop, On::Menu] {
        _ = set(places, port, on, false, None);
    }
    _ = std::fs::remove_file(icon(places, port));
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
