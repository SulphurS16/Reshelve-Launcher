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
    pub window: Option<WindowSize>,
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
            window: None,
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
