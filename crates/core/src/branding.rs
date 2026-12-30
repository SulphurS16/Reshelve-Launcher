//! The launcher's name and what follows from it, from `branding.toml`.

mod made {
    #![allow(dead_code)]
    include!(concat!(env!("OUT_DIR"), "/made.rs"));
}

pub use made::{DISCORD_APP, ID, NAME, OLD_IDS, REPOSITORY, UPDATE_KEY};
pub(crate) use made::{PORTS, WORDS};

/// What the files of a release are called before their version, as the ports' ones are: like the repository.
pub fn release_name() -> &'static str {
    REPOSITORY.rsplit('/').next().unwrap_or(ID)
}

/// Where a fault of the launcher itself is reported.
pub fn new_issue_page() -> String {
    format!("https://github.com/{REPOSITORY}/issues/new/choose")
}

/// In a test run the same program can pass for another version.
static OTHER: std::sync::OnceLock<String> = std::sync::OnceLock::new();

pub fn pass_for(version: String) {
    _ = OTHER.set(version);
}

/// The launcher's own version.
pub fn version() -> &'static str {
    OTHER.get().map_or(env!("CARGO_PKG_VERSION"), String::as_str)
}

/// What the launcher tells GitHub about itself, and nothing more.
pub fn user_agent() -> String {
    format!("{ID}/{}", version())
}
