//! The launcher's name and what follows from it, from `branding.toml`.

mod made {
    #![allow(dead_code)]
    include!(concat!(env!("OUT_DIR"), "/made.rs"));
}

pub use made::{DISCORD_APP, ID, NAME, OLD_IDS, REPOSITORY};
pub(crate) use made::{LANGUAGES, PORTS};

/// The launcher's own version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What the launcher tells GitHub about itself, and nothing more.
pub fn user_agent() -> String {
    format!("{ID}/{VERSION}")
}
