//! A game's PC settings, read from and written to the files the game itself uses. Only the value that
//! changes is written: every other line, remark and line ending stays as it is. The game must not be
//! running meanwhile, since it writes the whole file from its own memory.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use crate::catalog::{Group, Kind, Port, Row, Settings};
use crate::files::{beside, write_whole};

/// Each row's value as its file writes it, by the row's name. What the files don't say is at its
/// default.
pub type Values = BTreeMap<String, String>;

/// Words of small letters and hyphens are names in the language files. Others, such as `50%` or
/// `DLSS`, are shown as they are.
pub fn is_text(word: &str) -> bool {
    !word.is_empty() && word.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
}

pub fn rows(s: &Settings) -> impl Iterator<Item = &Row> {
    s.groups.iter().flat_map(|g: &Group| &g.rows)
}

fn file_of<'a>(s: &'a Settings, row: &'a Row) -> &'a str {
    row.file.as_deref().unwrap_or(&s.file)
}

/// A file of `name = value` lines.
struct Lines(String);

impl Lines {
    /// A file that isn't there, or isn't text, counts as empty, as it does for the games.
    fn read(path: &Path) -> Lines {
        Lines(std::fs::read(path).ok().and_then(|b| String::from_utf8(b).ok()).map(|t| t.trim_start_matches('\u{feff}').to_owned()).unwrap_or_default())
    }

    fn split(line: &str) -> Option<(&str, &str)> {
        let bare = line.trim();
        if bare.starts_with('#') { None } else { bare.split_once('=').map(|(k, v)| (k.trim(), v.trim())) }
    }

    /// The last line with a name is the one that counts.
    fn get(&self, key: &str) -> Option<&str> {
        self.0.lines().filter_map(Lines::split).rfind(|(k, _)| *k == key).map(|(_, v)| v)
    }

    fn set(&mut self, key: &str, value: &str) {
        let end = if self.0.contains("\r\n") { "\r\n" } else { "\n" };
        let lines: Vec<&str> = self.0.split_inclusive('\n').collect();
        let Some(at) = lines.iter().rposition(|l| Lines::split(l).is_some_and(|(k, _)| k == key)) else {
            // A new line looks like the ones that are there.
            let tight = lines.iter().filter(|l| Lines::split(l).is_some()).any(|l| l.contains('=') && !l.contains(" =") && !l.contains("= "));
            let gap = if self.0.is_empty() || self.0.ends_with('\n') { "" } else { end };
            let is = if tight { "=" } else { " = " };
            self.0 = format!("{}{gap}{key}{is}{value}{end}", self.0);
            return;
        };
        let line = lines[at];
        let equals = line.find('=').unwrap_or(0) + 1;
        let spaces = line[equals..].len() - line[equals..].trim_start_matches([' ', '\t']).len();
        let ending = &line[line.trim_end_matches(['\r', '\n']).len()..];
        let new = format!("{}{value}{ending}", &line[..equals + spaces]);
        self.0 = lines.iter().enumerate().map(|(i, l)| if i == at { new.as_str() } else { l }).collect();
    }
}

/// Reads them all. Presets are worked out from what they set.
pub fn read(port: &Port, player: &Path) -> Values {
    let Some(s) = &port.settings else { return Values::new() };
    let mut files: BTreeMap<&str, Lines> = BTreeMap::new();
    let mut values = Values::new();
    for r in rows(s).filter(|r| r.kind != Kind::Preset) {
        let file = file_of(s, r);
        let lines = files.entry(file).or_insert_with(|| Lines::read(&player.join(file)));
        let value = match &r.key {
            Some(k) => lines.get(k).map(str::to_owned),
            None => lines.0.lines().next().map(|l| l.trim().to_owned()),
        };
        values.insert(r.name.clone(), value.unwrap_or_else(|| r.default.clone()));
    }
    for r in rows(s).filter(|r| r.kind == Kind::Preset) {
        let same = |sets: &BTreeMap<String, String>| sets.iter().all(|(k, v)| rows(s).find(|o| o.key.as_ref() == Some(k)).and_then(|o| values.get(&o.name)) == Some(v));
        let now = r.choices.iter().position(|c| r.sets.get(c).is_some_and(same));
        // None of them fits: the first choice stands for a mix of the player's own.
        values.insert(r.name.clone(), r.value(now.unwrap_or(0)));
    }
    values
}

/// Writes one of them, and nothing else.
pub fn write(port: &Port, player: &Path, name: &str, value: &str) -> io::Result<()> {
    let s = port.settings.as_ref().ok_or(io::ErrorKind::NotFound)?;
    let row = rows(s).find(|r| r.name == name).ok_or(io::ErrorKind::NotFound)?;
    if value.contains(['\r', '\n']) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    if row.kind == Kind::Preset {
        let sets = (0..row.choices.len()).find(|i| row.value(*i) == value).and_then(|i| row.sets.get(&row.choices[i]));
        return put(&player.join(file_of(s, row)), sets.into_iter().flatten().map(|(k, v)| (k.as_str(), v.as_str())));
    }
    let path = player.join(file_of(s, row));
    match &row.key {
        Some(k) => put(&path, std::iter::once((k.as_str(), value))),
        None => write_whole(&path, format!("{value}\n").as_bytes()),
    }
}

/// Changes named lines of a file, which is made when it isn't there.
pub fn put<'a>(path: &Path, new: impl Iterator<Item = (&'a str, &'a str)>) -> io::Result<()> {
    let mut lines = Lines::read(path);
    if lines.0.is_empty() && path.metadata().is_ok_and(|m| m.len() > 0) {
        // Not text, so no game reads it either. It is kept beside, as a reset keeps it.
        log::warn!("{} isn't text and is set aside", path.display());
        std::fs::rename(path, beside(path, "bak"))?;
    }
    for (k, v) in new {
        lines.set(k, v);
    }
    write_whole(path, lines.0.as_bytes())
}

/// Puts the files aside, so the game starts with its defaults. Says whether there was anything.
pub fn reset(port: &Port, player: &Path) -> io::Result<bool> {
    let mut any = false;
    for f in port.settings.iter().flat_map(|s| &s.reset).map(|f| player.join(f)).filter(|f| f.is_file()) {
        std::fs::rename(&f, beside(&f, "bak"))?;
        any = true;
    }
    Ok(any)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn regaliant() -> Port {
        crate::catalog::load().into_iter().find(|p| p.id == "regaliant").unwrap()
    }

    #[test]
    fn only_the_value_that_changes_is_written() {
        let dir = std::env::temp_dir().join(format!("launcher-pc-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (port, file) = (regaliant(), dir.join("pcsettings.txt"));
        // As the game writes it, with a setting the launcher doesn't know and one that is there twice.
        let text = "# PC settings\nSetting_PC_Bloom = 0\nSetting_PC_New = 7\n\nSetting_PC_Vignette = 1\r\nSetting_PC_Vignette=0\nSetting_PC_MouseSensitivity = 1.25";
        std::fs::write(&file, text).unwrap();
        let v = read(&port, &dir);
        assert_eq!((v["bloom"].as_str(), v["vignette"].as_str(), v["mouse-sensitivity"].as_str(), v["frame-rate-limit"].as_str()), ("0", "0", "1.25", "1"));
        write(&port, &dir, "vignette", "1").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text.replace("Vignette=0", "Vignette=1"));
        write(&port, &dir, "frame-rate-limit", "2").unwrap();
        let now = std::fs::read_to_string(&file).unwrap();
        assert!(now.starts_with("# PC settings\nSetting_PC_Bloom = 0\nSetting_PC_New = 7\n\n") && now.contains("MouseSensitivity = 1.25\r\nSetting_PC_FrameRateLimit"), "{now:?}");
        assert_eq!(read(&port, &dir)["frame-rate-limit"], "2");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_other_files_keep_their_own_ways() {
        let dir = std::env::temp_dir().join(format!("launcher-pc-others-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let port = regaliant();
        let display = "# Display choices\nmonitor=\nresolution=\nrefresh=0\n";
        std::fs::write(dir.join("display.txt"), display).unwrap();
        write(&port, &dir, "resolution", "2560x1440").unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("display.txt")).unwrap(), display.replace("resolution=", "resolution=2560x1440"));
        write(&port, &dir, "sound-device", "{0.0.0.00000000}.{x}").unwrap();
        assert_eq!(read(&port, &dir)["sound-device"], "{0.0.0.00000000}.{x}");
        // A preset sets its four and is recognized again. Changing one of them makes it the player's own.
        write(&port, &dir, "quality-preset", "1").unwrap();
        let v = read(&port, &dir);
        assert_eq!((v["quality-preset"].as_str(), v["render-scale"].as_str(), v["shadow-distance"].as_str()), ("1", "3", "3"));
        write(&port, &dir, "shadow-distance", "0").unwrap();
        assert_eq!(read(&port, &dir)["quality-preset"], "0");
        assert!(reset(&port, &dir).unwrap() && !dir.join("display.txt").exists() && dir.join("display.txt.bak").is_file());
        let v = read(&port, &dir);
        assert_eq!((v["quality-preset"].as_str(), v["resolution"].as_str(), v["sound-device"].as_str()), ("3", "", ""));
        assert!(!reset(&port, &dir).unwrap());
        // A file that isn't text is no settings file, and is kept.
        std::fs::write(dir.join("pcsettings.txt"), [0xff, 0xfe, 0x41, 0x00]).unwrap();
        write(&port, &dir, "bloom", "0").unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("pcsettings.txt")).unwrap(), "Setting_PC_Bloom = 0\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
