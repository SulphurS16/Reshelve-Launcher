//! Puts a game or the launcher itself into Steam's list of games that aren't from Steam, so it can be played from
//! there, from the sofa or on a Steam Deck. A game starts through the launcher like any other shortcut. Steam keeps the list in one
//! file for each account and writes it from its own memory, so Steam has to be closed meanwhile.

use std::path::{Path, PathBuf};

use launcher_platform::Places;

use crate::files::write_whole;
use crate::shortcuts;
use crate::trouble::{Trouble, disk};

/// Pictures of a game for Steam's own pages, each a file of its kind.
#[derive(Clone, Debug, Default)]
pub struct Art {
    /// Upright, 600 by 900.
    pub cover: Vec<u8>,
    /// 920 by 430.
    pub wide: Vec<u8>,
    /// 1920 by 620, at the top of its page.
    pub hero: Vec<u8>,
    /// The name of the game alone, on nothing.
    pub logo: Vec<u8>,
}

impl Art {
    /// The files' names behind the number Steam knows the game by.
    fn files(&self) -> [(&'static str, &[u8]); 4] {
        [("p.jpg", &self.cover), (".jpg", &self.wide), ("_hero.jpg", &self.hero), ("_logo.png", &self.logo)]
    }
}

/// The folder of the account that used Steam last.
fn account(steam: &Path) -> Option<PathBuf> {
    /// Steam's long numbers for accounts begin here, and its folders are named by what is above.
    const FIRST: u64 = 76_561_197_960_265_728;
    let text = std::fs::read_to_string(steam.join("config/loginusers.vdf")).unwrap_or_default();
    let (mut now, mut last) = (None, None);
    for l in text.lines() {
        let words: Vec<&str> = l.split('"').skip(1).step_by(2).collect();
        match words[..] {
            [id] => now = id.parse::<u64>().ok().and_then(|n| n.checked_sub(FIRST)).or(now),
            [name, "1"] if name.eq_ignore_ascii_case("mostrecent") => last = now,
            _ => {}
        }
    }
    let users = steam.join("userdata");
    let by_name = last.or(now).map(|n| users.join(n.to_string())).filter(|p| p.is_dir());
    // Without that list the only account there is.
    by_name.or_else(|| {
        let mut all = std::fs::read_dir(&users).ok()?.flatten().map(|e| e.path()).filter(|p| p.join("config").is_dir() && !p.ends_with("0"));
        all.next().filter(|_| all.next().is_none())
    })
}

/// A game in Steam's list: what of it is looked at, and all of it as Steam wrote it.
struct Entry {
    name: String,
    options: String,
    body: Vec<u8>,
}

impl Entry {
    /// A game is known by what it is started with, whatever the player calls it in Steam. The launcher is started
    /// with nothing, like most others there, so it goes by its name.
    fn is(&self, e: shortcuts::Entry) -> bool {
        let words = e.words();
        self.options == words && (!words.is_empty() || self.name == e.name)
    }
}

/// Steam's own binary form: a kind, a name, and what it holds.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn byte(&mut self) -> Option<u8> {
        let b = *self.bytes.get(self.at)?;
        self.at += 1;
        Some(b)
    }

    fn text(&mut self) -> Option<&'a [u8]> {
        let rest = self.bytes.get(self.at..)?;
        let long = rest.iter().position(|b| *b == 0)?;
        self.at += long + 1;
        Some(&rest[..long])
    }

    /// Goes over everything up to the end of what is open, and hears each text in it with its name.
    fn over(&mut self, deep: usize, hear: &mut dyn FnMut(&[u8], &[u8])) -> Option<()> {
        if deep > 8 {
            return None;
        }
        loop {
            let kind = self.byte()?;
            if kind == 8 {
                return Some(());
            }
            let name = self.text()?;
            match kind {
                0 => self.over(deep + 1, &mut |_, _| {})?,
                1 => {
                    let text = self.text()?;
                    hear(name, text);
                }
                2 | 3 | 4 | 6 => self.at += 4,
                7 | 10 => self.at += 8,
                _ => return None,
            }
        }
    }
}

const HEAD: &[u8] = b"\0shortcuts\0";

/// The list as it is. None when it isn't what is known here, and then nothing is changed.
fn read(bytes: &[u8]) -> Option<Vec<Entry>> {
    if bytes.is_empty() {
        return Some(Vec::new());
    }
    let mut r = Reader { bytes, at: bytes.starts_with(HEAD).then_some(HEAD.len())? };
    let mut all = Vec::new();
    loop {
        match r.byte()? {
            8 => return Some(all),
            0 => {
                r.text()?;
                let from = r.at;
                let (mut name, mut options) = (String::new(), String::new());
                r.over(0, &mut |what, text| {
                    for (key, to) in [("AppName", &mut name), ("LaunchOptions", &mut options)] {
                        if what.eq_ignore_ascii_case(key.as_bytes()) {
                            *to = String::from_utf8_lossy(text).into_owned();
                        }
                    }
                })?;
                all.push(Entry { name, options, body: bytes[from..r.at].to_vec() });
            }
            _ => return None,
        }
    }
}

fn written(all: &[Entry]) -> Vec<u8> {
    let mut out = HEAD.to_vec();
    for (i, e) in all.iter().enumerate() {
        out.push(0);
        out.extend(i.to_string().as_bytes());
        out.push(0);
        out.extend(&e.body);
    }
    out.extend([8, 8]);
    out
}

/// The sum Steam's own numbers for such games come from.
fn crc(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |sum, b| (0..8).fold(sum ^ u32::from(*b), |s, _| if s & 1 == 1 { s >> 1 ^ 0xedb8_8320 } else { s >> 1 }))
}

/// The number Steam knows the game by.
fn number(program: &str, name: &str) -> u32 {
    crc(format!("{program}{name}").as_bytes()) | 0x8000_0000
}

fn made(e: shortcuts::Entry, program: &Path, icon: &Path) -> (u32, Entry) {
    let options = e.words();
    let exe = format!("\"{}\"", program.display());
    let folder = program.parent().map(|f| format!("\"{}\"", f.display())).unwrap_or_default();
    let id = number(&exe, e.name);
    let mut body = Vec::new();
    let mut whole = |name: &str, n: u32| {
        body.push(2);
        body.extend(name.as_bytes());
        body.push(0);
        body.extend(n.to_le_bytes());
    };
    whole("appid", id);
    let mut texts = Vec::new();
    for (name, text) in [("AppName", e.name), ("Exe", &exe), ("StartDir", &folder), ("icon", &icon.to_string_lossy()), ("ShortcutPath", ""), ("LaunchOptions", &options)] {
        texts.push(1);
        texts.extend([name.as_bytes(), b"\0", text.as_bytes(), b"\0"].concat());
    }
    body.extend(texts);
    let mut whole = |name: &str, n: u32| {
        body.push(2);
        body.extend(name.as_bytes());
        body.push(0);
        body.extend(n.to_le_bytes());
    };
    for (name, n) in [("IsHidden", 0), ("AllowDesktopConfig", 1), ("AllowOverlay", 1), ("OpenVR", 0), ("Devkit", 0), ("DevkitOverrideAppID", 0), ("LastPlayTime", 0)] {
        whole(name, n);
    }
    body.extend(b"\0tags\0\x08\x08");
    (id, Entry { name: e.name.to_owned(), options, body })
}

fn list(places: &Places) -> Option<(PathBuf, PathBuf)> {
    let config = account(places.steam.as_ref()?)?.join("config");
    Some((config.join("shortcuts.vdf"), config.join("grid")))
}

/// Whether Steam is here and somebody has used it.
pub fn there(places: &Places) -> bool {
    list(places).is_some()
}

pub fn has(places: &Places, what: shortcuts::Entry) -> bool {
    let bytes = list(places).and_then(|(l, _)| std::fs::read(l).ok()).unwrap_or_default();
    read(&bytes).is_some_and(|all| all.iter().any(|e| e.is(what)))
}

/// Puts it into Steam's list with its pictures, or takes it out again. The others stay as they are.
pub fn set(places: &Places, what: shortcuts::Entry, on: bool, art: &Art, icon: &Path) -> Result<(), Trouble> {
    let (file, grid) = list(places).ok_or(Trouble::NotThere)?;
    if !launcher_platform::processes_in(places.steam.as_deref().unwrap_or(Path::new("-"))).is_empty() {
        return Err(Trouble::SteamOpen);
    }
    let bytes = match std::fs::read(&file) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        r => r.map_err(|e| disk("Steam's list can't be read", &e))?,
    };
    let Some(mut all) = read(&bytes) else {
        log::error!("Steam's list isn't in a form that is known here, so it stays as it is");
        return Err(Trouble::CannotWrite);
    };
    all.retain(|e| !e.is(what));
    let (id, entry) = made(what, crate::own_update::program(), icon);
    if on {
        all.push(entry);
    }
    if !bytes.is_empty() {
        _ = std::fs::write(file.with_extension("vdf.reshelve-bak"), &bytes);
    }
    let failed = |e: std::io::Error| disk("Steam's list can't be written", &e);
    write_whole(&file, &written(&all)).map_err(failed)?;
    for (end, bytes) in art.files() {
        let at = grid.join(format!("{id}{end}"));
        if !on {
            _ = std::fs::remove_file(at);
        } else if !bytes.is_empty() {
            write_whole(&at, bytes).map_err(failed)?;
        }
    }
    log::info!("{} is {} Steam's list", what.name, if on { "in" } else { "out of" });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As Steam itself writes one, with things in it that aren't used here.
    fn theirs() -> Vec<u8> {
        let mut b = b"\0shortcuts\0\0".to_vec();
        b.extend(b"0\0\x02appid\0\x01\x02\x03\x84\x01AppName\0Doom\0\x01Exe\0\"C:\\doom.exe\"\0\x01LaunchOptions\0-fast\0\x02LastPlayTime\0\x08\x08\x08\x08\0tags\0\x010\0Old ones\0\x08\x08\x08\x08");
        b
    }

    #[test]
    fn a_game_goes_into_steams_list_and_out_again() {
        let root = std::env::temp_dir().join(format!("launcher-steam-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&root);
        let steam = root.join("steam");
        let config = steam.join("userdata/22202/config");
        std::fs::create_dir_all(&config).unwrap();
        std::fs::create_dir_all(steam.join("userdata/7/config")).unwrap();
        std::fs::create_dir_all(steam.join("config")).unwrap();
        std::fs::write(steam.join("config/loginusers.vdf"), "\"users\"\n{\n\t\"76561197960265735\"\n\t{\n\t\t\"MostRecent\"\t\t\"0\"\n\t}\n\t\"76561197960287930\"\n\t{\n\t\t\"AccountName\"\t\t\"x\"\n\t\t\"mostrecent\"\t\t\"1\"\n\t}\n}\n").unwrap();
        let places = Places::test("Name", &root);
        assert_eq!(places.steam, Some(steam.clone()));
        let port = crate::catalog::load().into_iter().find(|p| p.id == "regaliant").unwrap();
        let file = config.join("shortcuts.vdf");
        std::fs::write(&file, theirs()).unwrap();
        let port = shortcuts::Entry::from(&port);
        assert!(there(&places) && !has(&places, port));
        let art = Art { cover: b"c".to_vec(), wide: b"w".to_vec(), hero: b"h".to_vec(), logo: b"l".to_vec() };
        set(&places, port, true, &art, Path::new("i.ico")).unwrap();
        assert!(has(&places, port));
        let now = std::fs::read(&file).unwrap();
        // What was there is there as it was.
        let old = theirs();
        assert_eq!(now[..old.len() - 2], old[..old.len() - 2]);
        let all = read(&now).unwrap();
        assert_eq!((all.len(), all[1].options.as_str()), (2, "--play regaliant"));
        assert_eq!(std::fs::read_dir(config.join("grid")).unwrap().count(), 4);
        // Once more doesn't put it there twice.
        set(&places, port, true, &art, Path::new("i.ico")).unwrap();
        assert_eq!(read(&std::fs::read(&file).unwrap()).unwrap().len(), 2);
        // The launcher itself, which is started with nothing, as the player's own ones may be.
        assert!(!has(&places, shortcuts::LAUNCHER));
        set(&places, shortcuts::LAUNCHER, true, &art, Path::new("i.ico")).unwrap();
        let all = read(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(all.iter().map(|e| (e.name.as_str(), e.options.as_str())).collect::<Vec<_>>(), [("Doom", "-fast"), ("Demon's Souls", "--play regaliant"), ("Reshelve Launcher", "")]);
        set(&places, shortcuts::LAUNCHER, false, &art, Path::new("i.ico")).unwrap();
        assert!(!has(&places, shortcuts::LAUNCHER) && has(&places, port));
        set(&places, port, false, &art, Path::new("i.ico")).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), old);
        assert_eq!(std::fs::read_dir(config.join("grid")).unwrap().count(), 0);
        // A list in another form isn't touched.
        std::fs::write(&file, b"\0shortcuts\0\x33").unwrap();
        assert_eq!(set(&places, port, true, &art, Path::new("i.ico")), Err(Trouble::CannotWrite));
        assert_eq!(std::fs::read(&file).unwrap(), b"\0shortcuts\0\x33");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn the_sum_is_the_usual_one() {
        assert_eq!(crc(b"123456789"), 0xcbf4_3926);
    }
}
