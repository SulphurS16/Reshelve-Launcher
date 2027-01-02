//! The ports the launcher knows, one entry each in `catalog/`. An entry is data: everything the
//! launcher does with a port, it does because the entry says so.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Deserialize;

use crate::branding::PORTS;
use crate::version::Version;
use crate::words::say;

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
    /// Where players can support the ports' maker.
    pub support: Option<String>,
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
    /// What the port's own program answers when it is asked, by system.
    #[serde(default)]
    pub asks: BTreeMap<String, Asks>,
    /// The player's own copy of the game. Without it the port needs none, or finds it by itself.
    pub game_files: Option<GameFiles>,
    pub settings: Option<Settings>,
    pub keys: Option<Keys>,
    /// NVIDIA's files for DLSS, which no port may bring along.
    pub dlss: Option<Dlss>,
    pub notes: Option<Notes>,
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
    /// The two ground colours where there is no picture, top and bottom, and the light in their middle.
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
    /// How releases of earlier times began it.
    #[serde(default)]
    pub version_lines_before: Vec<String>,
    pub required: Vec<String>,
    /// The player's own files in the port's folder. An ending `/` is a whole folder.
    #[serde(default)]
    pub players: Vec<String>,
    /// Other things in the folder that aren't the launcher's to touch. `*` stands for anything.
    #[serde(default)]
    pub leave: Vec<String>,
    /// The list of its own files in the zip, a name on each line. What an update replaces and an
    /// uninstall removes goes by it.
    pub list: Option<String>,
    /// The same for releases without such a list: every file they have ever had.
    #[serde(default)]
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
    /// Its logs, in the cache folder.
    pub logs: Option<String>,
    /// What a session leaves there, with `{stamp}` for its time at the front, such as `{stamp}/game.log` in a folder
    /// of its own or `{stamp}.log`. That file is what a report needs.
    pub log: Option<String>,
    pub portable: Option<Portable>,
    pub cache_moved: Option<CacheMoved>,
    /// What an uninstall removes of the player folder, by name.
    pub settings: Vec<String>,
    /// The same for the saves, removed only when the player says so.
    pub saves: Vec<String>,
    /// A file in the player folder whose first line is the folder the saves are in now.
    pub saves_file: Option<String>,
    /// A setting that names the folder instead.
    pub saves_setting: Option<SavesSetting>,
    /// Pictures the player took in the game itself, in the player folder.
    pub screenshots: Option<String>,
    /// What it removes of the cache folder.
    pub caches: Vec<String>,
    /// Never removed, and neither is a folder with one of these in it.
    pub never: Vec<String>,
}

/// The setting that names another folder for the saves. In it they are in `folder`, where `{path}` is
/// what the setting says, or the folder the player chose where the port notes that in files (`noted`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SavesSetting {
    pub key: String,
    /// What the setting holds while the saves are in the usual place.
    #[serde(default)]
    pub usual: String,
    pub folder: String,
    /// The folder made for them in the one the player chooses, so they never lie among other things.
    pub own: String,
    /// The port's versions before this one don't know it.
    pub since: Option<Version>,
    pub noted: Option<Noted>,
}

/// The setting is one of a few numbers, and `word` among them stands for a folder of the player's own. Which one that
/// is the port has in files in the player folder (`noted`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Noted {
    pub word: String,
    /// The file whose one line is the folder the saves themselves are in.
    pub file: String,
    /// The one with a line for each folder they were in before.
    pub before: String,
}

impl SavesSetting {
    /// Where the saves are when the setting says this.
    pub fn within(&self, path: &str) -> PathBuf {
        self.folder.split('/').map(|p| if p == "{path}" { path } else { p }).collect()
    }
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
    /// The argument for a start though the shaders aren't prepared.
    pub unprepared: Option<String>,
    /// Set only in the launcher's own test runs: no sound, behind every other window.
    #[serde(default)]
    pub quiet: BTreeMap<String, String>,
    /// The same as arguments.
    #[serde(default)]
    pub quiet_args: Vec<String>,
    /// What is said when the game ends with one of these codes. Any other one just stopped it.
    #[serde(default)]
    pub ends: BTreeMap<String, String>,
    /// The game ends with this code when it starts itself again in another process.
    pub again: Option<u32>,
}

/// Questions the port's own program answers, so that its own rules decide.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Asks {
    /// Whether a folder holds a copy of the game it can use. `{game}` stands for the folder. It ends with
    /// 0 if so, and says what is wrong otherwise.
    #[serde(default)]
    pub check: Vec<String>,
    /// One more argument, and it reads every byte.
    pub whole: Option<String>,
    /// What this PC can do. It writes that into `pc_file` in the cache folder.
    #[serde(default)]
    pub pc: Vec<String>,
    pub pc_file: Option<String>,
    pub suits: Option<Suits>,
    pub shaders: Option<Shaders>,
}

/// The settings that suit this PC, for when there are none yet.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Suits {
    /// It says them as lines `name = value`, after a line about the PC.
    #[serde(default)]
    pub args: Vec<String>,
    /// Or they are in what it wrote about the PC, each behind this word.
    pub word: Option<String>,
    /// Settings that go with them.
    #[serde(default)]
    pub with: BTreeMap<String, String>,
    /// Or it writes them into its settings file itself when it is asked so, and says a line about the PC. A version
    /// that doesn't know the words yet ends with a code of its own.
    #[serde(default)]
    pub writes: Vec<String>,
    /// Or it picks them only as the game starts, into its settings file. It is started for that and ended as
    /// soon as they are there, before the game itself begins.
    #[serde(default)]
    pub by_start: bool,
    /// What such a start leaves, which says that a game was cut off. `{cache}` stands for the cache folder.
    #[serde(default)]
    pub leaves: Vec<String>,
}

/// Making the game's shaders for the player's graphics card before it is played.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Shaders {
    /// Whether they are all made. It says this line if so.
    pub made: Vec<String>,
    pub says: String,
    /// Makes them. It says `<done> <of>` on the way and ends when its input is closed.
    pub make: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Or it writes how far it is into this file in the cache folder, and ends when a file of the same
    /// name with the ending `.stop` is there.
    pub progress: Option<String>,
    /// The codes that say it can't be done or somebody else is at it. After any other one but 0 it goes
    /// on where it was.
    #[serde(default)]
    pub gives_up: Vec<u32>,
}

/// NVIDIA's files, fetched from NVIDIA once the player accepts its license.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dlss {
    /// Where they go. `{player}` and `{cache}` stand for the port's folders.
    pub folder: String,
    /// Where the player may have put them already, in the port's folder.
    pub beside: String,
    pub files: Vec<String>,
}

/// Notes the port leaves while the graphics driver is at something that may end it, so that its next start
/// goes around that (`notes`). `{player}` and `{cache}` stand for the port's folders, and `*` in a file's name
/// for anything.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Notes {
    /// DLSS couldn't start the last time while one of these is there.
    #[serde(default)]
    pub dlss_failed: Vec<String>,
    /// These go too when the player chooses it again.
    #[serde(default)]
    pub dlss_tried: Vec<String>,
    /// What the driver is at just now, with the seconds after which it hangs. They go when somebody ended the
    /// program, because then it wasn't the driver.
    #[serde(default)]
    pub at_work: BTreeMap<String, u64>,
}

/// The player's own copy of the game: how the port is told where it is, and what it has to hold.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct GameFiles {
    /// The file in the player folder whose first line says where the copy is.
    pub record: Option<String>,
    /// Or the setting that says it.
    pub setting: Option<String>,
    /// The setting for a game's update that lies apart from it, for ports that can be told.
    pub update: Option<String>,
    /// The port plays from a `.zar` archive too.
    #[serde(default)]
    pub archive: bool,
    /// The version of the game the port takes, as a player knows it.
    pub version: String,
    /// The numbers of the game's releases, in the port's own order. Of a folder around several games they tell its own.
    #[serde(default)]
    pub ids: Vec<String>,
    /// How the launcher checks it where the port's program doesn't answer that.
    pub rules: Option<Rules>,
}

/// What a copy of the game has to hold.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Rules {
    pub kind: GameKind,
    /// The releases the port takes, those it was tried with, and their one version.
    pub ids: Vec<String>,
    pub tried: Vec<String>,
    pub version: String,
    /// Programs that have to be there unlocked, together in the copy's folder or in `decrypted`.
    pub programs: Vec<String>,
    pub folders: Vec<String>,
    /// The game's own list of its files.
    pub list: Option<FileList>,
}

/// A list of all files of a game that is one of them itself (`whole`).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct FileList {
    pub file: String,
    /// The folder with a folder of voices for each language, of which a copy may hold some only.
    pub voices: Option<String>,
    /// Shapes with this in their name only cast a shadow. Nobody misses one while the shape it is made of is
    /// there, which has the same name without the mark at its end.
    pub shadows: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GameKind {
    /// `sce_sys/param.json` says what it is.
    Ps5,
    /// `sce_sys/param.sfo` does, and the update may lie in a folder of its own.
    Ps4,
}

/// Where the port writes what is unlocked. Names and pictures come from the player's own copy.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Achievements {
    pub kind: GameKind,
    /// The port's record, in the player folder. `*` stands for anything, and the newest one counts.
    pub file: String,
    /// Where the port wants the player's own trophy key, which opens the names of a PS4 game's.
    pub key: Option<String>,
    /// The setting that has the game show the hidden ones too, and what it is then.
    pub hidden: Option<(String, String)>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Saves {
    /// The save folder's name in the player folder, unless the port moved it.
    pub folder: String,
    /// What else goes into a backup, from the player folder.
    #[serde(default)]
    pub also: Vec<String>,
    /// Everything in a save folder that can be the port's, named from there. Where the player chose the folder
    /// anything may be in it, and nothing else is touched.
    pub ours: Vec<String>,
    /// What lies there and is no save, such as the list of trophies. A restore leaves it as it is.
    #[serde(default)]
    pub stays: Vec<String>,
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
    /// They stay in the player folder wherever the saves are.
    #[serde(default)]
    pub at_home: bool,
}

/// How saves from elsewhere come in.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Import {
    /// The file each save holds, by which it is known.
    pub holds: String,
    /// The names of the folders that are saves. Without any every folder with that file is one.
    #[serde(default)]
    pub saves: Vec<String>,
    /// The lowest and the highest number such a file begins with, and how long it is.
    pub begins: Option<[u32; 2]>,
    pub long: Option<u64>,
    /// The port takes them in by itself: from this folder in the player folder, at its next start, when a
    /// setting asks for it.
    pub waits: Option<Waits>,
    /// Or the launcher puts them there, named from the save folder. `{save}` is the save's own folder and
    /// `{title}` the release's folder there is.
    pub to: Option<String>,
    /// The release's folder where there is none yet.
    pub title: Option<String>,
    /// Only that one file belongs to the game. What else lies beside it is another program's.
    #[serde(default)]
    pub alone: bool,
    /// Or into the first of these places that is free.
    #[serde(default)]
    pub free: Vec<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Waits {
    pub folder: String,
    pub key: String,
    pub value: String,
}

/// The port's PC settings, in the files the game itself uses. Names, choices and hints are English and
/// those of the port's own launcher. `words` has them in the other languages.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Settings {
    /// The file they are in, in the player folder, unless a row names another one.
    pub file: String,
    /// Its names stand in sections, `[display]` and `window` for `display.window`.
    #[serde(default)]
    pub sections: bool,
    /// Where a name is there twice the first line counts, not the last one.
    #[serde(default)]
    pub first_counts: bool,
    /// The game takes changes at once, so they can be made while it runs.
    #[serde(default)]
    pub live: bool,
    /// How files of earlier versions are read, where they said things otherwise.
    pub older: Option<Older>,
    /// The files that Reset puts aside, and what it leaves as it is.
    pub reset: Vec<String>,
    #[serde(default)]
    pub keeps: Vec<String>,
    pub pages: Vec<Page>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Older {
    /// Regaliant up to 0.2.3 had the upscalers in its anti-aliasing and other sizes.
    Regaliant,
    /// Shadow of the Colossus up to 0.1.4 had the plants' far shadows with a far Foliage Distance only.
    Sotc,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub name: String,
    pub rows: Vec<Row>,
}

/// One setting.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Row {
    pub label: String,
    /// The port has it from this version on, or had it before that one (`Port::as_of`).
    pub since: Option<Version>,
    pub until: Option<Version>,
    /// Of its choices those that came with a later version than the setting itself.
    #[serde(default)]
    pub later: BTreeMap<Version, Vec<String>>,
    /// What it does, as the port's own launcher explains it. Said while the line is pointed at.
    pub hint: String,
    /// The game reads it at its start, so a change waits for the next one. Said behind the hint.
    #[serde(default)]
    pub restart: bool,
    #[serde(default)]
    pub kind: Kind,
    pub file: Option<String>,
    /// Its name in the file. Without one the file's first line is the value.
    pub key: Option<String>,
    /// What the file holds for it when nothing was ever changed.
    #[serde(default)]
    pub default: String,
    /// What it can be, as the file writes it and as it is called. For a switch off and on, where that
    /// isn't `off` and `on`. For a number the words it can be besides.
    #[serde(default)]
    pub choices: Vec<(String, String)>,
    /// The numbers offered. One of the player's own stands among them at its place.
    #[serde(default)]
    pub offers: Vec<f64>,
    /// What stands behind a number, such as ` %`.
    #[serde(default)]
    pub unit: String,
    /// Numbers that have a name.
    #[serde(default)]
    pub named: BTreeMap<String, String>,
    /// The file has 1.5 for 150.
    #[serde(default)]
    pub share: bool,
    /// The player can write a number of their own.
    pub own: Option<OwnNumber>,
    /// The choices that need something of the PC or of the port's folder.
    #[serde(default)]
    pub needs: BTreeMap<String, Need>,
    /// When it does nothing, and why.
    #[serde(default)]
    pub idle: Vec<Idle>,
    /// It isn't there at all without this.
    pub only: Option<Need>,
    /// Which of a list's choices the player's copy of the game has.
    pub there: Option<There>,
    /// How a list of the PC's things names them in the file.
    #[serde(default)]
    pub by: By,
    /// The usual sizes are offered too, not only the monitor's.
    #[serde(default)]
    pub usual: bool,
    /// Other settings that go back to their defaults when this one changes.
    #[serde(default)]
    pub clears: Vec<String>,
    /// It leads the port to the player's own big folders, so a run in a test folder doesn't have it.
    #[serde(default)]
    pub outside: bool,
    /// For a preset: what each choice sets. For a layout: the buttons it gives a control instead of those the
    /// control comes with.
    #[serde(default)]
    pub sets: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    #[default]
    Choice,
    Switch,
    Number,
    /// The choices come from the PC.
    Monitor,
    Resolution,
    RefreshRate,
    SoundDevice,
    /// A number whose words say the screen's rate, and no limit.
    FrameRate,
    /// Sets several others at once.
    Preset,
    /// Gives the controller's buttons all at once.
    Layout,
    /// Anything the player writes, such as a folder. Not shown as a row.
    Text,
}

/// A number the player writes, from the first to the second. It goes into the row's own line, or where a
/// choice stands for it into the line of `key`.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnNumber {
    pub range: [f64; 2],
    pub choice: Option<String>,
    pub key: Option<String>,
    #[serde(default)]
    pub default: String,
}

/// Something a PC, a graphics card or the port's folder has or hasn't.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Need {
    Dlss,
    Fsr,
    Xess,
    Reflex,
    AntiLag,
    RayTracing,
    /// A card of NVIDIA's RTX 50 series, which alone makes more than one frame between two.
    Rtx50,
    /// More than one screen, one that shows HDR, a picture wider than most.
    Screens,
    Hdr,
    Wide,
    /// More than one graphics card.
    Cards,
    /// These files, in the port's folder or among NVIDIA's own.
    Files(Vec<String>),
}

/// `says` why the setting does nothing while `key` is one of `is`, isn't one of `not`, or the PC lacks
/// something.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Idle {
    pub key: Option<String>,
    #[serde(default)]
    pub is: Vec<String>,
    #[serde(default)]
    pub not: Vec<String>,
    pub lacks: Option<Need>,
    pub says: String,
}

/// The file or folder a language of the game is known by, with `{}` for its name there. `names` has that
/// for choices whose value in the settings is another one.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct There {
    pub at: String,
    #[serde(default)]
    pub names: BTreeMap<String, String>,
    /// Smaller files only hold its place.
    #[serde(default)]
    pub over: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum By {
    /// The name a player knows.
    #[default]
    Name,
    /// The system's own.
    Id,
}

/// Every key and button of the game, in the port's own file.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
pub struct Keys {
    pub kind: KeysKind,
    pub file: String,
    /// The name of a control's line, with `{}` for the control: its keys, and its controller's buttons.
    #[serde(default)]
    pub keys: String,
    #[serde(default)]
    pub buttons: String,
    /// What the file calls the keys.
    pub names: KeyNames,
    /// The port's own launcher gives a control a second key too.
    #[serde(default)]
    pub second: bool,
    /// The controller's buttons as the file and as an Xbox controller call them.
    pub pad: Vec<(String, String)>,
    pub controls: Vec<Control>,
    /// What a file made for the first time begins with.
    #[serde(default)]
    pub head: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum KeysKind {
    /// A line for each control with all of its inputs.
    Controls,
    /// A line for each input with what it does.
    Inputs,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum KeyNames {
    /// `LShift`, `Esc`, `Mouse1` for the left button.
    Regaliant,
    /// `LShift`, `Escape`, `MouseLeft`.
    Sotc,
    /// `LeftShift`, `Escape`, `Mouse1`. A letter is the key where an American keyboard has it.
    Iss,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Control {
    pub id: String,
    pub label: String,
    /// What it is good for, where the port says so.
    pub hint: Option<String>,
    /// What it comes with.
    #[serde(default)]
    pub keys: String,
    #[serde(default)]
    pub pad: String,
    /// The buttons a file means that has other lines but none for this one, where those aren't what it comes with.
    pub unsaid: Option<String>,
}

/// Said of a setting the game reads at its start, as the ports say it.
const RESTART: &str = "Needs a game restart.";

impl Row {
    /// What it does, in the player's language.
    pub fn explained(&self) -> String {
        let does = say(&self.hint);
        if self.restart { format!("{does} {}", say(RESTART)) } else { does }
    }

    /// What it is known by in the launcher.
    pub fn id(&self) -> &str {
        self.key.as_deref().or(self.file.as_deref()).unwrap_or(&self.label)
    }

    /// The two values of a switch.
    pub fn off_and_on(&self) -> (&str, &str) {
        match &self.choices[..] {
            [off, on] => (&off.0, &on.0),
            _ => ("off", "on"),
        }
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
    /// The entry as it is for one version of the port: without the settings and choices that came later and those that
    /// are gone by then. A version that doesn't know a value takes its own default for it, so none is offered there.
    pub fn as_of(&self, version: &Version) -> Port {
        let mut port = self.clone();
        for k in port.places.values_mut() {
            k.saves_setting = k.saves_setting.take().filter(|s| s.since.as_ref().is_none_or(|since| version >= since));
        }
        let mut gone = Vec::new();
        let pages = port.settings.as_mut().map(|s| &mut s.pages);
        for page in pages.into_iter().flatten() {
            page.rows.retain(|r| {
                let has = r.since.as_ref().is_none_or(|v| version >= v) && r.until.as_ref().is_none_or(|v| version < v);
                if !has {
                    gone.push(r.id().to_owned());
                }
                has
            });
            for r in &mut page.rows {
                let later: Vec<&String> = r.later.iter().filter(|(v, _)| version < *v).flat_map(|(_, c)| c).collect();
                r.choices.retain(|c| !later.contains(&&c.0));
            }
        }
        // A preset sets only what is there.
        for r in port.settings.iter_mut().flat_map(|s| &mut s.pages).flat_map(|p| &mut p.rows).filter(|r| r.kind == Kind::Preset) {
            r.sets.retain(|c, _| r.choices.iter().any(|(v, _)| v == c));
            r.sets.values_mut().for_each(|s| s.retain(|k, _| !gone.contains(k)));
        }
        port
    }

    /// The console the game was made for.
    pub fn console(&self) -> GameKind {
        let rules = self.game_files.as_ref().and_then(|g| g.rules.as_ref()).map(|r| r.kind);
        rules.or(self.achievements.as_ref().map(|a| a.kind)).unwrap_or(GameKind::Ps4)
    }

    /// The game's own list of its files.
    pub fn file_list(&self) -> Option<&FileList> {
        self.game_files.as_ref()?.rules.as_ref()?.list.as_ref()
    }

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

    pub fn asks(&self) -> Option<&Asks> {
        self.asks.get(launcher_platform::SYSTEM)
    }

    /// A setting by its name in the port's files.
    pub fn row(&self, id: &str) -> Option<&Row> {
        self.settings.iter().flat_map(|s| &s.pages).flat_map(|p| &p.rows).find(|r| r.id() == id)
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

/// An entry out of its text alone.
pub(crate) fn one(id: &str, text: &str) -> Option<Port> {
    entry(id, text, BTreeMap::new())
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
    use crate::words;

    /// Every text of an entry that is shown.
    fn texts(p: &Port) -> Vec<String> {
        let mut all: Vec<String> = p.start.values().flat_map(|s| s.ends.values().cloned()).collect();
        for page in p.settings.iter().flat_map(|s| &s.pages) {
            all.push(page.name.clone());
            for r in &page.rows {
                all.extend([r.label.clone(), r.hint.clone()]);
                // Languages are called by their own names.
                if r.there.is_none() {
                    all.extend(r.choices.iter().map(|c| c.1.clone()));
                }
                all.extend(r.named.values().cloned());
                all.extend(r.idle.iter().map(|i| i.says.clone()));
            }
        }
        all.push(RESTART.into());
        all.extend(p.keys.iter().flat_map(|k| &k.controls).flat_map(|c| std::iter::once(c.label.clone()).chain(c.hint.clone())));
        all.extend(p.keys.iter().flat_map(|k| &k.pad).map(|c| c.1.clone()));
        all.sort();
        all.dedup();
        all
    }

    #[test]
    fn every_entry_is_whole() {
        for (id, text, _) in PORTS {
            toml::from_str::<Port>(text).unwrap_or_else(|e| panic!("{id}: {e}"));
            let p = load().into_iter().find(|p| p.id == *id).unwrap();
            assert!(!p.game.is_empty() && !p.port.is_empty(), "{id}");
            for file in p.art.picture.iter().map(|p| &p.file) {
                assert!(p.art_file(file).is_some(), "{id} has no {file}");
            }
            if let Some(s) = &p.settings {
                let rows: Vec<&Row> = s.pages.iter().flat_map(|p| &p.rows).collect();
                let has = |k: &str| rows.iter().any(|r| r.id() == k);
                for r in &rows {
                    let at = format!("{id}: {}", r.label);
                    assert_eq!(rows.iter().filter(|o| o.id() == r.id()).count(), 1, "{at} is there twice");
                    let listed = matches!(r.kind, Kind::Choice | Kind::Preset | Kind::Layout);
                    assert!(!listed || !r.choices.is_empty(), "{at} has no choices");
                    assert!(r.hint.ends_with('.'), "{at} doesn't say what it does");
                    if r.kind == Kind::Choice {
                        assert!(r.choices.iter().any(|c| c.0 == r.default), "{at} has no choice for its default {}", r.default);
                    }
                    if r.kind == Kind::Switch {
                        assert!(r.choices.is_empty() || r.choices.len() == 2, "{at}");
                        assert!([r.off_and_on().0, r.off_and_on().1].contains(&r.default.as_str()), "{at} has the default {}", r.default);
                    }
                    if matches!(r.kind, Kind::Number | Kind::FrameRate) {
                        assert!(!r.offers.is_empty(), "{at} offers no numbers");
                        assert!(r.default.parse::<f64>().is_ok() || r.choices.iter().any(|c| c.0 == r.default), "{at} has the default {}", r.default);
                    }
                    assert!(r.needs.keys().all(|c| r.choices.iter().any(|(v, _)| v == c)), "{at} needs something for what it hasn't got");
                    assert!(r.idle.iter().filter_map(|i| i.key.as_ref()).chain(&r.clears).all(|k| has(k)), "{at} goes by a setting there isn't");
                    assert!(r.there.iter().flat_map(|t| t.names.keys()).all(|v| r.choices.iter().any(|c| c.0 == *v)), "{at}");
                    assert!(r.later.values().flatten().all(|v| *v != r.default && r.choices.iter().any(|c| c.0 == *v)), "{at} has no such later choice");
                    if r.kind == Kind::Layout {
                        assert!(r.choices.iter().all(|c| r.sets.contains_key(&c.0)), "{at} gives nothing for a choice");
                        let k = p.keys.as_ref().unwrap();
                        assert!(r.sets.values().flatten().all(|(c, b)| k.controls.iter().any(|o| o.id == *c) && k.pad.iter().any(|(n, _)| n == b)), "{at}");
                    }
                    if r.kind == Kind::Preset {
                        assert!(r.choices.iter().all(|c| r.sets.contains_key(&c.0)), "{at} sets nothing for a choice");
                        for (k, v) in r.sets.values().flatten() {
                            let o = rows.iter().find(|r| r.id() == k).unwrap_or_else(|| panic!("{at} sets {k}"));
                            assert!(o.choices.iter().any(|c| c.0 == *v) || o.off_and_on().0 == v || o.off_and_on().1 == v || v.parse::<f64>().is_ok(), "{at} sets {k} to {v}");
                        }
                    }
                }
            }
            if let Some(k) = &p.keys {
                for c in &k.controls {
                    assert_eq!(k.controls.iter().filter(|o| o.id == c.id).count(), 1, "{id}: {} is there twice", c.id);
                    for b in c.pad.split(',').chain(c.unsaid.iter().flat_map(|u| u.split(','))).map(str::trim).filter(|b| !b.is_empty()) {
                        assert!(k.pad.iter().any(|(n, _)| n == b), "{id}: there is no button {b}");
                    }
                }
            }
            assert!(p.achievements.iter().filter_map(|a| a.hidden.as_ref()).all(|(k, _)| p.row(k).is_some()), "{id}");
            for t in texts(&p) {
                assert!(words::known(&t), "{id}: {t:?} isn't in i18n/en.txt");
                assert!(!t.contains([':', ';']) || t.len() <= 5, "{id}: {t:?} has a colon or a semicolon");
            }
            for k in p.places.values() {
                assert!(k.log.as_ref().is_none_or(|l| k.logs.is_some() && l.starts_with("{stamp}") && !l.contains(['\\', '*'])), "{id}: {:?}", k.log);
            }
            for n in p.notes.iter().flat_map(|n| n.dlss_failed.iter().chain(&n.dlss_tried).chain(n.at_work.keys())) {
                assert!((n.starts_with("{cache}/") || n.starts_with("{player}/")) && !n.contains("..") && !n.contains('\\'), "{id}: {n}");
            }
            if let Some(r) = &p.repository {
                assert_eq!(r.split('/').count(), 2, "{id}: {r}");
            }
            assert!(p.discord.iter().all(|d| d.starts_with("https://discord.gg/")) && p.support.iter().all(|d| d.starts_with("https://www.patreon.com/")), "{id}");
            for (system, r) in &p.release {
                assert!(["windows", "linux", "macos"].contains(&system.as_str()), "{id}: {system}");
                for pattern in [&r.tag, &r.zip, &r.version_line] {
                    assert_eq!(pattern.matches("{version}").count(), 1, "{id}: {pattern}");
                }
                assert_eq!(r.signature.is_some(), r.public_key.is_some(), "{id} signs, or it doesn't");
                assert!(r.required.contains(&r.program) && r.required.contains(&r.version_file), "{id}");
                for name in r.required.iter().chain(&r.players).chain(&r.leave).chain(&r.own).chain(&r.list) {
                    assert!(!name.contains('\\') && !name.starts_with('/') && !name.contains(".."), "{id}: {name}");
                }
                assert!(r.list.is_some() || r.required.iter().all(|f| crate::package::belongs(&r.own, f)), "{id}: a required file isn't its own");
                assert!(p.places.contains_key(system), "{id} doesn't say where it keeps its things on {system}");
                assert!(r.public_key.iter().all(|k| crate::package::key(k).is_some()), "{id}: the public key can't be read");
            }
        }
        assert_eq!(load().len(), PORTS.len());
    }
}
