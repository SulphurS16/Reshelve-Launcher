//! The launcher's own settings.

use std::path::{Path, PathBuf};

use launcher_platform::Places;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Look {
    #[default]
    Dark,
    Light,
}

/// What the launcher does while a game it started runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum WhilePlaying {
    #[default]
    Minimize,
    StayOpen,
    Hide,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct WindowSize {
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "kebab-case")]
pub struct Settings {
    pub look: Look,
    /// None follows the system's language.
    pub language: Option<String>,
    /// None is the usual place.
    pub library_folder: Option<PathBuf>,
    pub while_playing: WhilePlaying,
    pub discord_status: bool,
    /// The launcher itself. Each game has its own.
    pub update_automatically: bool,
    /// The version of the launcher the player went back from, which doesn't come again by itself.
    pub declined: Option<String>,
    pub window: Option<WindowSize>,
    /// The whole screen and everything larger, for a TV.
    pub big_screen: bool,
    /// Whether the library is there beside a game's page.
    pub library_open: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            look: Look::Dark,
            language: None,
            library_folder: None,
            while_playing: WhilePlaying::Minimize,
            discord_status: true,
            update_automatically: false,
            declined: None,
            big_screen: false,
            window: None,
            library_open: true,
        }
    }
}

pub fn path(places: &Places) -> PathBuf {
    places.own_config.join("settings.toml")
}

impl Settings {
    pub fn load(places: &Places) -> Settings {
        crate::files::read_own(&path(places))
    }

    pub fn save(&self, places: &Places) {
        _ = crate::files::write_own(&path(places), self);
    }

    pub fn library(&self, places: &Places) -> PathBuf {
        self.library_folder.clone().filter(|p: &PathBuf| p.is_absolute() || Path::new(p).has_root()).unwrap_or_else(|| places.default_library())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_chosen_is_there_again() {
        let root = std::env::temp_dir().join(format!("launcher-settings-{}", std::process::id()));
        let places = Places::test("Name", &root);
        assert_eq!(Settings::load(&places), Settings::default());
        let s = Settings {
            look: Look::Light,
            language: Some("en".into()),
            library_folder: Some(root.join("Games")),
            while_playing: WhilePlaying::StayOpen,
            discord_status: false,
            update_automatically: true,
            declined: Some("0.2.0".into()),
            big_screen: true,
            window: Some(WindowSize { width: 1000.5, height: 700.0, maximized: true }),
            library_open: false,
        };
        s.save(&places);
        assert_eq!(Settings::load(&places), s);
        assert_eq!(s.library(&places), root.join("Games"));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
