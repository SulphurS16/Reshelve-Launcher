//! The ports the launcher knows, one entry each in `catalog/`. An entry is data: everything the
//! launcher does with a port, it does because the entry says so.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::branding::PORTS;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Port {
    /// The name of its folder in the catalog, and its name in the launcher's own files.
    #[serde(skip)]
    pub id: String,
    /// The game, which is what players look for.
    pub game: String,
    /// The port's own name.
    pub port: String,
    /// `owner/name` on GitHub. None until it is settled, and the port shows as coming.
    pub repository: Option<String>,
    pub discord: Option<String>,
    pub art: Art,
    /// Its releases, by system. A system that isn't here has no build.
    #[serde(default)]
    pub release: BTreeMap<String, Release>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Art {
    /// The port's logo on a clear ground, a file beside the entry.
    pub logo: Option<String>,
    /// The card's two ground colours, top and bottom, and the light in its middle.
    pub ground: [Colour; 2],
    pub glow: Colour,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    /// Names with `{version}` in them.
    pub tag: String,
    pub zip: String,
    pub signature: Option<String>,
    pub public_key: Option<String>,
    /// The program that is the game itself, never the port's own launcher.
    pub program: String,
    pub version_file: String,
    pub version_line: String,
    pub required: Vec<String>,
    /// The player's own files in the port's folder. An ending `/` is a whole folder.
    #[serde(default)]
    pub players: Vec<String>,
    /// Other things in the folder that aren't the launcher's to touch. `*` stands for anything.
    #[serde(default)]
    pub leave: Vec<String>,
}

/// A colour written `#rrggbb`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colour(pub [u8; 3]);

impl<'de> Deserialize<'de> for Colour {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Colour, D::Error> {
        let text = String::deserialize(d)?;
        let part = |i: usize| text.get(i..i + 2).and_then(|t| u8::from_str_radix(t, 16).ok());
        match (text.len(), text.starts_with('#'), part(1), part(3), part(5)) {
            (7, true, Some(r), Some(g), Some(b)) => Ok(Colour([r, g, b])),
            _ => Err(serde::de::Error::custom(format!("{text:?} is not a colour like #1a2b3c"))),
        }
    }
}

impl Port {
    /// Its release for the system the launcher runs on.
    pub fn here(&self) -> Option<&Release> {
        self.release.get(launcher_platform::SYSTEM)
    }

    /// A file from its folder in the catalog.
    pub fn art_file(&self, name: &str) -> Option<&'static [u8]> {
        let (_, _, files) = PORTS.iter().find(|(id, _, _)| *id == self.id)?;
        files.iter().find(|(n, _)| *n == name).map(|(_, b)| *b)
    }

    pub fn github_page(&self) -> Option<String> {
        self.repository.as_ref().map(|r| format!("https://github.com/{r}"))
    }

    pub fn new_issue_page(&self) -> Option<String> {
        self.github_page().map(|p| format!("{p}/issues/new/choose"))
    }
}

/// Every port, in the catalog's order. An entry that can't be read is left out and logged: the
/// launcher's own build checks them all, so a player never sees that.
pub fn load() -> Vec<Port> {
    PORTS
        .iter()
        .filter_map(|(id, text, _)| match toml::from_str::<Port>(text) {
            Ok(p) => Some(Port { id: (*id).to_owned(), ..p }),
            Err(e) => {
                log::error!("the catalog's entry for {id} can't be read: {}", e.message());
                None
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_is_whole() {
        for (id, text, _) in PORTS {
            let p = Port { id: (*id).to_owned(), ..toml::from_str::<Port>(text).unwrap_or_else(|e| panic!("{id}: {e}")) };
            assert!(!p.game.is_empty() && !p.port.is_empty(), "{id}");
            if let Some(logo) = &p.art.logo {
                assert!(p.art_file(logo).is_some(), "{id} has no {logo}");
            }
            if let Some(r) = &p.repository {
                assert_eq!(r.split('/').count(), 2, "{id}: {r}");
            }
            assert!(p.discord.iter().all(|d| d.starts_with("https://discord.gg/")), "{id}");
            for (system, r) in &p.release {
                assert!(["windows", "linux", "macos"].contains(&system.as_str()), "{id}: {system}");
                for pattern in [&r.tag, &r.zip, &r.version_line] {
                    assert_eq!(pattern.matches("{version}").count(), 1, "{id}: {pattern}");
                }
                assert_eq!(r.signature.is_some(), r.public_key.is_some(), "{id} signs, or it doesn't");
                assert!(r.required.contains(&r.program) && r.required.contains(&r.version_file), "{id}");
                for name in r.required.iter().chain(&r.players).chain(&r.leave) {
                    assert!(!name.contains('\\') && !name.starts_with('/') && !name.contains(".."), "{id}: {name}");
                }
            }
        }
        assert_eq!(load().len(), PORTS.len());
    }
}
