//! The ports the launcher knows, one entry each in `catalog/`. An entry is data: everything the
//! launcher does with a port, it does because the entry says so.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use serde::Deserialize;

use crate::branding::PORTS;

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Port {
    /// The name of its folder in the catalog, and its name in the launcher's own files.
    #[serde(skip)]
    pub id: String,
    /// The game, which is what players look for.
    pub game: String,
    /// The port's own name.
    pub port: String,
    /// Other names its game goes by, as programs that take screenshots write them.
    #[serde(default)]
    pub also_called: Vec<String>,
    /// `owner/name` on GitHub. None until it is settled, and the port shows as coming.
    pub repository: Option<String>,
    pub discord: Option<String>,
    pub art: Art,
    /// Its releases, by system. A system that isn't here has no build.
    #[serde(default)]
    pub release: BTreeMap<String, Release>,
    /// Where it keeps its things on the player's PC, by system.
    #[serde(default)]
    pub places: BTreeMap<String, Keeps>,
    /// How its game is started, by system.
    #[serde(default)]
    pub start: BTreeMap<String, Start>,
    /// The player's own copy of the game. Without it the port needs none, or finds it by itself.
    pub game_files: Option<GameFiles>,
    pub settings: Option<Settings>,
    pub achievements: Option<Achievements>,
    pub saves: Option<Saves>,
    /// The files beside its entry.
    #[serde(skip)]
    files: Arc<BTreeMap<String, Cow<'static, [u8]>>>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Art {
    /// A real screenshot of the port, for the top of its page.
    pub picture: Option<Picture>,
    /// Another one for its card. Without it the card shows the page's.
    pub card: Option<Picture>,
    /// The port's logo on a clear ground, for a port without a picture.
    pub logo: Option<String>,
    /// The card's two ground colours, top and bottom, and the light in its middle.
    pub ground: [Colour; 2],
    pub glow: Colour,
}

/// A picture beside the entry.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Picture {
    pub file: String,
    /// The point that stays in sight when the picture is cut to fit: from the left and from the top,
    /// 0 to 1.
    #[serde(default = "middle")]
    pub focus: [f32; 2],
    /// Another one for where the picture is very small, if that point shows little there.
    pub small: Option<[f32; 2]>,
}

fn middle() -> [f32; 2] {
    [0.5, 0.5]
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
    /// Every file its releases have had, for a copy the player unzipped: what an update replaces and
    /// an uninstall removes there.
    pub own: Vec<String>,
}

/// Where a port keeps its things. `{roaming}`, `{local}`, `{documents}` and `{saved-games}` are the
/// player's folders, `{folder}` is the port's own.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Keeps {
    /// Settings, saves, achievements.
    pub player: String,
    /// What can be made again: caches, logs.
    pub cache: String,
    /// Its logs, in the cache folder. Each session has a folder there named by its time.
    pub logs: Option<String>,
    pub portable: Option<Portable>,
    pub cache_moved: Option<CacheMoved>,
    /// What an uninstall removes of the player folder, by name.
    pub settings: Vec<String>,
    /// The same for the saves, removed only when the player says so.
    pub saves: Vec<String>,
    /// A file in the player folder whose first line is the folder the saves are in now.
    pub saves_file: Option<String>,
    /// What it removes of the cache folder.
    pub caches: Vec<String>,
    /// Never removed, and neither is a folder with one of these in it.
    pub never: Vec<String>,
}

/// With `file` in the port's folder, all of its things are in `folder`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Portable {
    pub file: String,
    pub folder: String,
}

/// A file in the player folder with a line `key = path` can move the cache to `folder`, where
/// `{path}` is what the line says.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CacheMoved {
    pub file: String,
    pub key: String,
    pub folder: String,
}

/// How the game is started: the release's program, from its own folder.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Start {
    #[serde(default)]
    pub args: Vec<String>,
    /// The argument for one start that leaves the player's settings aside.
    pub safe_mode: Option<String>,
    /// Set only in the launcher's own test runs: no sound, behind every other window.
    #[serde(default)]
    pub quiet: BTreeMap<String, String>,
    /// What is said when the game ends with one of these codes, by the text's name.
    #[serde(default)]
    pub ends: BTreeMap<String, String>,
}

/// The player's own copy of the game: how the port is told where it is, and what it has to hold.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct GameFiles {
    pub kind: GameKind,
    /// The file in the player folder whose first line says where the copy is.
    pub record: String,
    /// The releases the port takes, and their one version.
    pub ids: Vec<String>,
    pub version: String,
    /// Programs that have to be there unlocked, together in the copy's folder or in `decrypted`.
    pub programs: Vec<String>,
    pub folders: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GameKind {
    /// `sce_sys/param.json` says what it is.
    Ps5,
}

/// Where the port writes what is unlocked. Names and pictures come from the player's own copy.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Achievements {
    pub kind: GameKind,
    /// The port's record, in the player folder.
    pub file: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Saves {
    /// The save folder's name in the player folder, unless the port moved it.
    pub folder: String,
    /// What else goes into a backup, from the player folder.
    #[serde(default)]
    pub also: Vec<String>,
    /// The backups the port makes itself.
    pub own_backups: Option<OwnBackups>,
    pub import: Option<Import>,
}

/// Where a port's own backups are, beside its save folder, and which save each one is of. Words in
/// braces stand for a folder of any name, `{stamp}` for the time it was made.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct OwnBackups {
    pub at: String,
    pub of: String,
}

/// The port takes in saves from elsewhere by itself: from a folder in the player folder, at its
/// next start, when a setting asks for it.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Import {
    pub folder: String,
    pub key: String,
    pub value: String,
    /// The names of the folders that are saves, and the file each of them holds.
    pub saves: Vec<String>,
    pub holds: String,
}

/// The port's PC settings, in the files the game itself uses.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Settings {
    /// The file they are in, in the player folder, unless a row names another one.
    pub file: String,
    /// The files that Reset puts aside.
    pub reset: Vec<String>,
    pub groups: Vec<Group>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Group {
    pub name: String,
    pub rows: Vec<Row>,
}

/// One setting. Names and choices in small letters are names in the language files, anything else
/// is shown as it is.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Row {
    pub name: String,
    #[serde(default)]
    pub kind: Kind,
    pub file: Option<String>,
    /// Its name in the file. Without one the file's first line is the value.
    pub key: Option<String>,
    #[serde(default)]
    pub choices: Vec<String>,
    /// How the file writes the choices, where that isn't 0, 1, 2 and so on.
    #[serde(default)]
    pub values: Vec<String>,
    /// What the file holds for it when nothing was ever changed.
    #[serde(default = "zero")]
    pub default: String,
    /// The least and the most of a number, and its step.
    pub range: Option<[f64; 3]>,
    /// A choice that is only there with a file in the port's folder.
    #[serde(default)]
    pub needs: BTreeMap<String, String>,
    /// The whole row, the same way.
    pub only_with: Option<String>,
    /// It leads the port to the player's own big folders, so a run in a test folder doesn't have it.
    #[serde(default)]
    pub outside: bool,
    /// For a preset: what each choice sets.
    #[serde(default)]
    pub sets: BTreeMap<String, BTreeMap<String, String>>,
}

fn zero() -> String {
    "0".into()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    #[default]
    Choice,
    Switch,
    Number,
    /// The choices come from the PC. Nothing in the file is the main monitor, the desktop's own
    /// resolution, the system's own sound device.
    Monitor,
    Resolution,
    RefreshRate,
    SoundDevice,
    /// Sets several others at once.
    Preset,
}

impl Row {
    /// How the file writes a choice.
    pub fn value(&self, choice: usize) -> String {
        self.values.get(choice).cloned().unwrap_or_else(|| choice.to_string())
    }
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

    pub fn keeps(&self) -> Option<&Keeps> {
        self.places.get(launcher_platform::SYSTEM)
    }

    pub fn starts(&self) -> Option<&Start> {
        self.start.get(launcher_platform::SYSTEM)
    }

    /// A file from its folder in the catalog.
    pub fn art_file(&self, name: &str) -> Option<&[u8]> {
        self.files.get(name).map(AsRef::as_ref)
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
    PORTS.iter().filter_map(|(id, text, files)| entry(id, text, files.iter().map(|(n, b)| ((*n).to_owned(), Cow::Borrowed(*b))).collect())).collect()
}

/// The same from a folder on the disk, for test runs with a port of their own.
pub fn load_from(folder: &Path) -> std::io::Result<Vec<Port>> {
    #[derive(Deserialize)]
    struct List {
        ports: Vec<String>,
    }
    let list: List = toml::from_str(&std::fs::read_to_string(folder.join("ports.toml"))?).map_err(std::io::Error::other)?;
    let mut ports = Vec::new();
    for id in &list.ports {
        let mut files = BTreeMap::new();
        for e in std::fs::read_dir(folder.join(id))?.flatten() {
            files.insert(e.file_name().to_string_lossy().into_owned(), Cow::Owned(std::fs::read(e.path())?));
        }
        ports.extend(entry(id, &std::fs::read_to_string(folder.join(id).join("port.toml"))?, files));
    }
    Ok(ports)
}

fn entry(id: &str, text: &str, files: BTreeMap<String, Cow<'static, [u8]>>) -> Option<Port> {
    match toml::from_str::<Port>(text) {
        Ok(p) => Some(Port { id: id.to_owned(), files: Arc::new(files), ..p }),
        Err(e) => {
            log::error!("the catalog's entry for {id} can't be read: {}", e.message());
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_is_whole() {
        for (id, text, _) in PORTS {
            toml::from_str::<Port>(text).unwrap_or_else(|e| panic!("{id}: {e}"));
            let p = load().into_iter().find(|p| p.id == *id).unwrap();
            assert!(!p.game.is_empty() && !p.port.is_empty(), "{id}");
            for file in p.art.logo.iter().chain(p.art.picture.iter().chain(&p.art.card).map(|p| &p.file)) {
                assert!(p.art_file(file).is_some(), "{id} has no {file}");
            }
            let mut words: Vec<String> = p.start.values().flat_map(|s| s.ends.values().cloned()).collect();
            let mut keys = Vec::new();
            for g in p.settings.iter().flat_map(|s| &s.groups) {
                words.push(format!("pc-group-{}", g.name));
                for r in &g.rows {
                    words.push(format!("pc-{}", r.name));
                    words.extend(r.choices.iter().filter(|c| crate::pc_settings::is_text(c)).map(|c| format!("pc-choice-{c}")));
                    assert!(r.values.is_empty() || r.values.len() == r.choices.len(), "{id}: {}", r.name);
                    assert_eq!(matches!(r.kind, Kind::Choice | Kind::Preset), !r.choices.is_empty(), "{id}: {}", r.name);
                    assert_eq!(r.kind == Kind::Number, r.range.is_some(), "{id}: {}", r.name);
                    if r.kind == Kind::Choice {
                        assert!((0..r.choices.len()).any(|i| r.value(i) == r.default), "{id}: {} has no choice for its default", r.name);
                    }
                    assert!(r.needs.keys().all(|c| r.choices.contains(c)), "{id}: {}", r.name);
                    keys.extend(r.key.clone().map(|k| (r.file.clone(), k)));
                    for set in r.sets.values().flatten() {
                        assert!(p.settings.iter().flat_map(|s| &s.groups).flat_map(|g| &g.rows).any(|r| r.key.as_ref() == Some(set.0)), "{id}: {} sets {}", r.name, set.0);
                    }
                }
            }
            for w in &words {
                assert!(crate::text::has(w), "{id}: there is no text named {w}");
            }
            let all = keys.len();
            keys.sort();
            keys.dedup();
            assert_eq!(all, keys.len(), "{id} has a setting twice");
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
                for name in r.required.iter().chain(&r.players).chain(&r.leave).chain(&r.own) {
                    assert!(!name.contains('\\') && !name.starts_with('/') && !name.contains(".."), "{id}: {name}");
                }
                assert!(r.required.iter().all(|f| crate::package::belongs(&r.own, f)), "{id}: a required file isn't its own");
                assert!(p.places.contains_key(system), "{id} doesn't say where it keeps its things on {system}");
                assert!(r.public_key.iter().all(|k| crate::package::key(k).is_some()), "{id}: the public key can't be read");
            }
        }
        assert_eq!(load().len(), PORTS.len());
    }
}
