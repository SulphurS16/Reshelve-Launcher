//! A game's PC settings, read from and written to the files the game itself uses. Only the value that
//! changes is written: every other line, remark and line ending stays as it is. Most games write the
//! whole file from their own memory, so they must not be running meanwhile.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use launcher_platform::Monitor;

use crate::catalog::{By, Idle, Kind, Need, Older, Port, Row, Settings, There};
use crate::files::{beside, write_whole};
use crate::keys;
use crate::words::{fill, say};

/// Each row's value as its file writes it, by the row's id. What the files don't say is at its default.
pub type Values = BTreeMap<String, String>;

pub fn rows(s: &Settings) -> impl Iterator<Item = &Row> {
    s.pages.iter().flat_map(|p| &p.rows)
}

fn file_of<'a>(s: &'a Settings, row: &'a Row) -> &'a str {
    row.file.as_deref().unwrap_or(&s.file)
}

/// A file of `name = value` lines, with sections or without.
#[derive(Clone, Debug, Default)]
struct Lines {
    text: String,
    sections: bool,
    first_counts: bool,
}

/// What a line without a remark behind it says.
fn bare(value: &str) -> &str {
    match value.find(" #").or_else(|| value.find("\t#")) {
        Some(at) => value[..at].trim_end(),
        None if value.starts_with('#') => "",
        None => value,
    }
}

impl Lines {
    /// A file that isn't there is empty. One that isn't text counts as empty too, as it does for the
    /// games. One that can't be read just now is an error, so nothing is written over it.
    fn read(path: &Path, s: Option<&Settings>) -> io::Result<Lines> {
        let text = match std::fs::read(path) {
            Ok(b) => String::from_utf8(b).unwrap_or_default().trim_start_matches('\u{feff}').to_owned(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e),
        };
        let own = s.filter(|s| path.ends_with(&s.file));
        Ok(Lines { text, sections: own.is_some_and(|s| s.sections), first_counts: own.is_some_and(|s| s.first_counts) })
    }

    /// Every line, with the whole name it gives a value to and that value.
    fn all(&self) -> Vec<(&str, Option<(String, &str)>)> {
        let mut section = String::new();
        self.text
            .split_inclusive('\n')
            .map(|line| {
                let t = line.trim();
                if t.is_empty() || t.starts_with('#') || self.sections && t.starts_with(';') {
                    return (line, None);
                }
                if let Some(name) = t.strip_prefix('[').and_then(|t| t.strip_suffix(']')).filter(|_| self.sections) {
                    section = name.trim().to_ascii_lowercase();
                    return (line, None);
                }
                let said = t.split_once('=').map(|(k, v)| (if section.is_empty() { k.trim().to_ascii_lowercase() } else { format!("{section}.{}", k.trim().to_ascii_lowercase()) }, v.trim()));
                (line, said)
            })
            .collect()
    }

    /// Whether it gives any name a value.
    fn says_something(&self) -> bool {
        self.all().iter().any(|(_, s)| s.is_some())
    }

    fn get(&self, key: &str) -> Option<&str> {
        let key = key.to_ascii_lowercase();
        let mut found = self.all().into_iter().filter_map(|(_, s)| s.filter(|(k, _)| *k == key).map(|(_, v)| v)).collect::<Vec<_>>();
        if self.first_counts { found.first().copied() } else { found.pop() }
    }

    /// Gives a name another value on every line that has it, or adds a line. `whole`: a `#` in the value
    /// belongs to it.
    fn set(&mut self, key: &str, value: &str, whole: bool) {
        let lower = key.to_ascii_lowercase();
        let all = self.all();
        if all.iter().any(|(_, s)| s.as_ref().is_some_and(|(k, _)| *k == lower)) {
            let new: String = all
                .iter()
                .map(|(line, s)| {
                    let Some((_, old)) = s.as_ref().filter(|(k, _)| *k == lower) else { return (*line).to_owned() };
                    let equals = line.find('=').unwrap_or(0) + 1;
                    let gap = line[equals..].len() - line[equals..].trim_start_matches([' ', '\t']).len();
                    let ending = &line[line.trim_end_matches(['\r', '\n']).len()..];
                    let remark = if whole { "" } else { &old[bare(old).len()..] };
                    format!("{}{value}{remark}{ending}", &line[..equals + gap])
                })
                .collect();
            self.text = new;
            return;
        }
        let end = if self.text.contains("\r\n") { "\r\n" } else { "\n" };
        // A new line looks like the ones that are there.
        let tight = all.iter().filter(|(_, s)| s.is_some()).any(|(l, _)| !l.contains(" =") && !l.contains("= "));
        let is = if tight { "=" } else { " = " };
        let (section, name) = if self.sections { key.split_once('.').unwrap_or(("", key)) } else { ("", key) };
        let line = format!("{name}{is}{value}{end}");
        let mut lines: Vec<String> = all.iter().map(|(l, _)| (*l).to_owned()).collect();
        if let Some(l) = lines.last_mut().filter(|l| !l.ends_with('\n')) {
            l.push_str(end);
        }
        if section.is_empty() {
            lines.push(line);
        } else {
            let head = |l: &String| l.trim().strip_prefix('[').and_then(|l| l.strip_suffix(']')).map(|n| n.trim().to_ascii_lowercase());
            match lines.iter().rposition(|l| head(l).is_some_and(|n| n == section.to_ascii_lowercase())) {
                // Behind the last line of its section that says something.
                Some(at) => {
                    let last = lines[at + 1..].iter().position(|l| head(l).is_some()).map_or(lines.len(), |n| at + 1 + n);
                    let to = lines[at..last].iter().rposition(|l| !l.trim().is_empty()).map_or(last, |n| at + n + 1);
                    lines.insert(to, line);
                }
                None => {
                    if !lines.is_empty() {
                        lines.push(end.to_owned());
                    }
                    lines.push(format!("[{section}]{end}"));
                    lines.push(line);
                }
            }
        }
        self.text = lines.concat();
    }

    fn remove(&mut self, key: &str) {
        let key = key.to_ascii_lowercase();
        self.text = self.all().iter().filter(|(_, s)| s.as_ref().is_none_or(|(k, _)| *k != key)).map(|(l, _)| *l).collect();
    }
}

/// A value may hold the sign of a remark itself: a folder, and names the system gives.
fn whole(kind: Kind) -> bool {
    matches!(kind, Kind::Text | Kind::Monitor | Kind::SoundDevice)
}

/// A value as the row knows it, whatever its letters' case is.
fn tidy(r: &Row, value: &str) -> String {
    let v = if whole(r.kind) { value } else { bare(value) };
    if let Some((c, _)) = r.choices.iter().find(|c| c.0.eq_ignore_ascii_case(v)) {
        return c.clone();
    }
    if r.kind == Kind::Switch {
        let (off, on) = r.off_and_on();
        return match v.to_ascii_lowercase().as_str() {
            "on" | "1" | "true" | "yes" => on.to_owned(),
            "off" | "0" | "false" | "no" => off.to_owned(),
            _ => r.default.clone(),
        };
    }
    v.to_owned()
}

/// Reads them all. Presets are worked out from what they set.
pub fn read(port: &Port, player: &Path) -> Values {
    let Some(s) = &port.settings else { return Values::new() };
    let mut files: BTreeMap<&str, Lines> = BTreeMap::new();
    let mut values = Values::new();
    for r in rows(s).filter(|r| !matches!(r.kind, Kind::Preset | Kind::Layout)) {
        let file = file_of(s, r);
        let lines = files.entry(file).or_insert_with(|| {
            let mut l = Lines::read(&player.join(file), Some(s)).inspect_err(|e| log::warn!("{file} can't be read: {e}")).unwrap_or_default();
            if file == s.file {
                renew(port, s, &mut l);
            }
            l
        });
        let said = match &r.key {
            Some(k) => lines.get(k).map(str::to_owned),
            None => lines.text.lines().next().map(|l| l.trim().to_owned()),
        };
        values.insert(r.id().to_owned(), said.map_or_else(|| r.default.clone(), |v| tidy(r, &v)));
        if let Some((key, o)) = r.own.as_ref().and_then(|o| Some((o.key.as_ref()?, o))) {
            values.insert(key.clone(), lines.get(key).map_or_else(|| o.default.clone(), str::to_owned));
        }
    }
    // The settings no page has, such as where the game is.
    let more = port.game_files.iter().flat_map(|g| g.setting.iter().chain(&g.update)).chain(port.keeps().and_then(|k| k.saves_setting.as_ref()).map(|w| &w.key));
    for key in more {
        if let Some(l) = files.get(s.file.as_str()) {
            values.insert(key.clone(), l.get(key).unwrap_or_default().to_owned());
        }
    }
    for r in rows(s).filter(|r| r.kind == Kind::Preset) {
        let now = r.choices.iter().find(|c| r.sets.get(&c.0).is_some_and(|sets| sets.iter().all(|(k, v)| values.get(k).is_some_and(|now| same(now, v)))));
        // None of them fits: it is a mix of the player's own.
        values.insert(r.id().to_owned(), now.map(|c| c.0.clone()).unwrap_or_default());
    }
    for r in rows(s).filter(|r| r.kind == Kind::Layout) {
        values.insert(r.id().to_owned(), keys::layout(port, player, r));
    }
    values
}

fn same(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b) || matches!((a.parse::<f64>(), b.parse::<f64>()), (Ok(a), Ok(b)) if (a - b).abs() < 1e-6)
}

/// One of them by its name, which may stand on no page.
pub fn one(port: &Port, player: &Path, key: &str) -> Option<String> {
    line(port, &player.join(&port.settings.as_ref()?.file), key)
}

/// What a line of one of the port's files says.
pub fn line(port: &Port, path: &Path, key: &str) -> Option<String> {
    Lines::read(path, port.settings.as_ref()).ok()?.get(key).map(str::to_owned)
}

/// What each of these lines says, or nothing at all where the file isn't there or gives no name a value.
pub fn lines(port: &Port, path: &Path, keys: &[String]) -> Option<Vec<Option<String>>> {
    let l = Lines::read(path, port.settings.as_ref()).ok().filter(Lines::says_something)?;
    Some(keys.iter().map(|k| l.get(k).map(str::to_owned)).collect())
}

/// Writes one of them, with what goes along with it, and nothing else.
pub fn write(port: &Port, player: &Path, id: &str, value: &str) -> io::Result<()> {
    let s = port.settings.as_ref().ok_or(io::ErrorKind::NotFound)?;
    let row = rows(s).find(|r| r.id() == id || r.own.as_ref().is_some_and(|o| o.key.as_deref() == Some(id)));
    if value.contains(['\r', '\n']) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let Some(row) = row else { return put(port, &player.join(&s.file), &[(id, value)]) };
    let path = player.join(file_of(s, row));
    if row.kind == Kind::Preset {
        let sets: Vec<(&str, &str)> = row.sets.get(value).into_iter().flatten().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        return put(port, &path, &sets);
    }
    if row.kind == Kind::Layout {
        return keys::lay_out(port, player, row, value);
    }
    if row.key.is_none() {
        return write_whole(&path, format!("{value}\n").as_bytes());
    }
    let mut lines = open(port, &path)?;
    if s.older == Some(Older::Sotc) && path.ends_with(&s.file) {
        // What followed from the old value stays as it was.
        renew(port, s, &mut lines);
    }
    lines.set(id, value, whole(row.kind));
    for k in &row.clears {
        if let Some(o) = rows(s).find(|r| r.id() == k).filter(|_| lines.get(k).is_some()) {
            lines.set(k, &o.default, true);
        }
    }
    write_whole(&path, lines.text.as_bytes())
}

/// A file as it is, to be changed. One that isn't text is no settings file, and is kept beside.
fn open(port: &Port, path: &Path) -> io::Result<Lines> {
    let mut lines = Lines::read(path, port.settings.as_ref())?;
    if lines.text.is_empty() && path.metadata().is_ok_and(|m| m.len() > 0) {
        log::warn!("{} isn't text and is set aside", path.display());
        std::fs::rename(path, beside(path, "bak"))?;
    }
    if let Some(k) = port.keys.as_ref().filter(|k| path.ends_with(&k.file) && !lines.says_something()) {
        for (name, buttons) in keys::said_first(k) {
            lines.set(&name, &buttons, true);
        }
    }
    Ok(lines)
}

/// Changes named lines of a port's file, which is made when it isn't there.
pub fn put(port: &Port, path: &Path, new: &[(&str, &str)]) -> io::Result<()> {
    let mut lines = open(port, path)?;
    for (k, v) in new {
        let kind = port.row(k).map_or(Kind::Text, |r| r.kind);
        lines.set(k, v, whole(kind));
    }
    write_whole(path, lines.text.as_bytes())
}

/// Takes lines out of a port's file.
pub fn take(port: &Port, path: &Path, keys: &[&str]) -> io::Result<()> {
    let mut lines = open(port, path)?;
    keys.iter().for_each(|k| lines.remove(k));
    write_whole(path, lines.text.as_bytes())
}

/// Puts the files aside, so the game starts with its defaults. What isn't a matter of taste stays, such
/// as where the game is. Says whether there was anything.
pub fn reset(port: &Port, player: &Path) -> io::Result<bool> {
    let Some(s) = &port.settings else { return Ok(false) };
    let main = player.join(&s.file);
    let before = Lines::read(&main, Some(s))?;
    let kept: Vec<(&str, String)> = s.keeps.iter().filter_map(|k| Some((k.as_str(), before.get(k)?.to_owned()))).collect();
    let mut any = false;
    for f in s.reset.iter().map(|f| player.join(f)).filter(|f| f.is_file()) {
        std::fs::rename(&f, beside(&f, "bak"))?;
        any = true;
    }
    if !kept.is_empty() {
        put(port, &main, &kept.iter().map(|(k, v)| (*k, v.as_str())).collect::<Vec<_>>())?;
    }
    Ok(any)
}

/// What a file of an earlier version says, as the port reads it now.
fn renew(port: &Port, s: &Settings, l: &mut Lines) {
    match s.older {
        Some(Older::Regaliant) => renew_regaliant(l),
        Some(Older::Sotc) if port.row("foliage_shadows").is_some() => renew_sotc(l),
        _ => {}
    }
}

/// Up to 0.1.4 the plants' far shadows came with a Foliage Distance beyond the PS4's and had no line of their own.
fn renew_sotc(l: &mut Lines) {
    let far = l.get("foliage").map(bare).is_some_and(|v| ["high", "ultra"].contains(&v) || v.parse::<u32>().is_ok_and(|n| n > 100));
    if far && l.get("foliage_shadows").is_none() {
        l.set("foliage_shadows", "pro", true);
    }
}

/// What Regaliant up to 0.2.3 kept otherwise, as 0.3.0 and later read it: the makers' upscalers stood in
/// the anti-aliasing with sizes of their own, the frame rate limit was one of three, and what the player
/// never touched was something else than today.
fn renew_regaliant(l: &mut Lines) {
    let of = |l: &Lines, id: &str| l.get(&format!("Setting_PC_{id}")).and_then(|v| v.parse::<f32>().ok()).map(|v| v as usize);
    if l.text.is_empty() || of(l, "Upscaling").is_some() {
        return;
    }
    let mut new: Vec<(&str, usize)> = Vec::new();
    let anti_aliasing = of(l, "AntiAliasing");
    let maker = anti_aliasing.filter(|a| *a >= 2);
    let earlier = of(l, "Scale").is_none();
    if earlier {
        new.extend([("VSync", 0), ("WindowMode", 0), ("AspectRatio", 1), ("FrameLimit", match of(l, "FrameRateLimit") { Some(0) => 0, Some(2) => 7, _ => 1 })]);
        match of(l, "GeometryDetail") {
            Some(2) => l.set("Setting_PC_GeometryDetail", "0", true),
            Some(3) => l.set("Setting_PC_GeometryDetail", "4", true),
            _ => {}
        }
    }
    // How large the picture was drawn, in percent.
    let drawn = match (of(l, "Scale"), maker) {
        (Some(n), _) => n,
        (None, Some(_)) => [100, 67, 58, 50, 33].get(of(l, "UpscaleMode").unwrap_or(1)).copied().unwrap_or(67),
        (None, None) => [0, 50, 60, 67, 75, 85, 100, 125, 150, 200].get(of(l, "RenderScale").unwrap_or(0)).copied().unwrap_or(0),
    };
    match maker {
        Some(m) => new.extend([("Upscaling", m), ("Scale", 100), ("UpscalingQuality", match drawn { 1..=41 => 4, 42..=53 => 3, 54..=62 => 2, 63..=85 => 1, _ => 0 })]),
        None => {
            new.extend([("Upscaling", 0), ("Scale", drawn)]);
            if anti_aliasing == Some(1) {
                new.push(("Smoothing", 0));
            }
        }
    }
    new.extend(of(l, "UiSize").map(|n| ("HudSize", n)));
    for (id, v) in new {
        let key = format!("Setting_PC_{id}");
        // The sizes and the upscaler are what they came to, anything else only where nothing says it yet.
        if l.get(&key).is_none() || matches!(id, "Scale" | "Upscaling" | "UpscalingQuality") {
            l.set(&key, &v.to_string(), true);
        }
    }
}

// ---- What this PC offers, and how it is called ----

/// What the port's program found this PC can do.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pc {
    /// It has said so.
    pub known: bool,
    /// The graphics card can do DLSS, with NVIDIA's file for it or without.
    pub dlss: bool,
    pub fsr: bool,
    pub xess: bool,
    pub reflex: bool,
    pub anti_lag: bool,
    pub rays: bool,
    pub cards: Vec<String>,
    /// No card here can draw the game.
    pub no_card: bool,
    /// Settings that suit it.
    pub first: Vec<(String, String)>,
}

impl Pc {
    /// Out of the file the ports' programs write for whoever starts them. `word` marks what suits the PC.
    pub fn read(text: &str, word: Option<&str>) -> Pc {
        let mut pc = Pc { known: !text.trim().is_empty(), ..Pc::default() };
        for (k, v) in text.lines().filter(|l| !l.trim_start().starts_with('#')).filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim(), v.trim())) {
            let on = v == "on";
            match k {
                // `file`: only NVIDIA's file is missing. `failed`: it couldn't start the last time.
                "dlss" => pc.dlss |= on || v == "file" || v == "failed",
                "rtx" => pc.dlss |= on,
                "fsr" => pc.fsr = on,
                "xess" => pc.xess = on,
                "reflex" => pc.reflex = on,
                "antilag" => pc.anti_lag = on,
                "rays" => pc.rays = on,
                "card" => pc.cards.push(v.to_owned()),
                "no-card" => pc.no_card = true,
                k if Some(k) == word => pc.first.extend(v.split_once(' ').map(|(k, v)| (k.to_owned(), v.trim().to_owned()))),
                _ => {}
            }
        }
        pc
    }

    /// The same for a port whose program doesn't say, by what the graphics cards are called and which files
    /// it brought along.
    pub fn guess(cards: &[String], has: impl Fn(&str) -> bool) -> Pc {
        let any = |w: &str| cards.iter().any(|c| c.to_ascii_uppercase().contains(w));
        Pc {
            known: !cards.is_empty(),
            dlss: any("RTX"),
            fsr: has("upscalers/amd_fidelityfx_loader_vk.dll") && has("upscalers/amd_fidelityfx_upscaler_vk.dll"),
            xess: has("upscalers/libxess.dll"),
            reflex: any("NVIDIA"),
            anti_lag: any("AMD") || any("RADEON"),
            rays: true,
            cards: cards.to_vec(),
            ..Pc::default()
        }
    }
}

/// Whether a card is one of NVIDIA's RTX 50 series, by its name. An RTX 5000 for workstations is none of them.
fn rtx_50(card: &str) -> bool {
    let number = card.split("RTX ").nth(1).map(|n| n.as_bytes()).unwrap_or_default();
    matches!(number, [b'5', b'0', b'5'..=b'9', b'0', ..]) && !number.get(4).is_some_and(u8::is_ascii_digit)
}

/// Everything a list of settings goes by.
pub struct Here<'a> {
    pub values: &'a Values,
    pub pc: &'a Pc,
    pub monitors: &'a [Monitor],
    pub sounds: &'a [(String, String)],
    /// Whether one of these files is in the port's folder or among NVIDIA's own.
    pub files: &'a dyn Fn(&[String]) -> bool,
    /// Whether the player's copy of the game has a choice, such as a language. None while that isn't known.
    pub there: &'a dyn Fn(&There, &str) -> Option<bool>,
}

impl Here<'_> {
    /// The monitor the game is set to, which decides what it can show.
    pub fn monitor(&self, s: &Settings) -> Option<&Monitor> {
        let set = rows(s).find(|r| r.kind == Kind::Monitor).and_then(|r| Some((self.values.get(r.id())?, r.by)));
        let named = set.and_then(|(v, by)| self.monitors.iter().find(|m| !v.is_empty() && if by == By::Id { m.id.eq_ignore_ascii_case(v) } else { m.name.eq_ignore_ascii_case(v) }));
        named.or_else(|| self.monitors.iter().find(|m| m.main)).or(self.monitors.first())
    }

    /// How large the picture is, by the settings or else the monitor's own size.
    fn picture(&self, s: &Settings) -> Option<(u32, u32)> {
        let set = rows(s).find(|r| r.kind == Kind::Resolution).and_then(|r| size(self.values.get(r.id())?));
        set.or_else(|| self.monitor(s).map(|m| (m.now.0, m.now.1)))
    }

    pub fn has(&self, s: &Settings, n: &Need) -> bool {
        match n {
            Need::Dlss => self.pc.dlss,
            Need::Fsr => self.pc.fsr,
            Need::Xess => self.pc.xess,
            Need::Reflex => self.pc.reflex,
            Need::AntiLag => self.pc.anti_lag,
            // Nothing is said of what isn't known yet.
            Need::RayTracing => self.pc.rays || !self.pc.known,
            Need::Rtx50 => self.pc.cards.iter().any(|c| rtx_50(c)),
            Need::Screens => self.monitors.len() != 1,
            Need::Hdr => self.monitor(s).and_then(|m| m.hdr) != Some(false),
            Need::Wide => self.picture(s).is_none_or(|(w, h)| w as f32 / h.max(1) as f32 > 1.8),
            Need::Cards => self.pc.cards.len() > 1,
            Need::Files(f) => (self.files)(f),
        }
    }

    /// Why a setting does nothing as things are.
    pub fn idle(&self, s: &Settings, r: &Row) -> Option<String> {
        let holds = |i: &Idle| {
            let now = i.key.as_ref().and_then(|k| self.values.get(k));
            let by_key = now.is_some_and(|v| i.is.contains(v) || !i.not.is_empty() && !i.not.contains(v));
            by_key || i.lacks.as_ref().is_some_and(|n| !self.has(s, n))
        };
        r.idle.iter().find(|i| holds(i)).map(|i| say(&i.says))
    }

    /// Whether a row is there at all.
    pub fn shows(&self, s: &Settings, r: &Row) -> bool {
        r.kind != Kind::Text && r.only.as_ref().is_none_or(|n| self.has(s, n) || self.values.get(r.id()).is_some_and(|v| *v != r.default))
    }

    /// Everything a row can be here, as the file writes it and as the player reads it. What it is now is
    /// always among them.
    pub fn offers(&self, s: &Settings, r: &Row) -> Vec<(String, String)> {
        let now = self.values.get(r.id()).cloned().unwrap_or_else(|| r.default.clone());
        let words = || -> Vec<(String, String)> {
            let there = |v: &str| r.there.as_ref().is_none_or(|t| (self.there)(t, v).unwrap_or(true) || v == r.default && !t.names.contains_key(v));
            let has = |v: &str| r.needs.get(v).is_none_or(|n| self.has(s, n)) && there(v);
            r.choices.iter().filter(|(v, _)| *v == now || has(v)).map(|(v, n)| (v.clone(), if r.there.is_some() && !crate::words::known(n) { n.clone() } else { say(n) })).collect()
        };
        let auto = |text: String| (r.default.clone(), text);
        let mut all = match r.kind {
            Kind::Choice => words(),
            Kind::Switch => {
                let (off, on) = r.off_and_on();
                vec![(on.to_owned(), say("On")), (off.to_owned(), say("Off"))]
            }
            Kind::Preset | Kind::Layout => {
                let mut l = words();
                if now.is_empty() {
                    l.push((String::new(), say("Custom")));
                }
                l
            }
            Kind::Number => words().into_iter().chain(numbers(r, &now)).collect(),
            Kind::FrameRate => {
                let hz = self.monitor(s).map(|m| m.now.2).filter(|n| *n > 0);
                let words = words().into_iter().map(|(v, n)| match hz {
                    Some(hz) if r.choices.iter().any(|c| c.0 == v && c.1 == "Match Screen") => (v, fill("Match Screen ({})", &[&hz.to_string()])),
                    _ => (v, n),
                });
                numbers(r, &now).into_iter().chain(words).collect()
            }
            Kind::Monitor => std::iter::once(auto(say("Automatic")))
                .chain(self.monitors.iter().map(|m| (if r.by == By::Id { m.id.clone() } else { m.name.clone() }, m.name.clone())))
                .collect(),
            Kind::SoundDevice => std::iter::once(auto(say("Automatic"))).chain(self.sounds.iter().map(|(id, n)| (if r.by == By::Id { id.clone() } else { n.clone() }, n.clone()))).collect(),
            Kind::Resolution => {
                let modes = self.monitor(s).map(|m| m.modes.as_slice()).unwrap_or_default();
                let mut l: Vec<(u32, u32)> = modes.iter().map(|m| (m.0, m.1)).filter(|(w, h)| *w >= 1280 && *h >= 720 && w % 2 == 0 && h % 2 == 0).collect();
                if r.usual {
                    l.extend(SIZES);
                }
                l.extend(size(&now));
                l.sort_by_key(|(w, h)| (u64::from(*w) * u64::from(*h), *w));
                l.dedup();
                let own = self.monitor(s).map_or_else(|| say("Automatic"), |m| fill("Automatic ({})", &[&format!("{} x {}", m.now.0, m.now.1)]));
                std::iter::once(auto(own)).chain(l.into_iter().map(|z| (format!("{}x{}", z.0, z.1), shape(z)))).collect()
            }
            Kind::RefreshRate => {
                let modes = self.monitor(s).map(|m| m.modes.as_slice()).unwrap_or_default();
                let of = |z: Option<(u32, u32)>| modes.iter().filter(|m| z.is_none_or(|z| (m.0, m.1) == z)).map(|m| m.2).collect::<Vec<_>>();
                let mut l = of(self.picture(s));
                if l.is_empty() {
                    l = of(None);
                }
                l.extend(now.parse::<u32>().ok().filter(|_| now != r.default));
                l.sort_unstable();
                l.dedup();
                std::iter::once(auto(say("Automatic"))).chain(l.iter().map(|hz| (hz.to_string(), format!("{hz} Hz")))).collect()
            }
            Kind::Text => Vec::new(),
        };
        if !all.iter().any(|(v, _)| same(v, &now)) {
            // Something this PC doesn't have now, or a newer version of the port knows. It stays chosen. A
            // monitor that isn't there leaves the game on the main one.
            let gone = r.kind == Kind::Monitor;
            let name = if gone { say("Automatic") } else { called(r, &now) };
            if gone {
                all.remove(0);
                all.insert(0, (now, name));
            } else {
                all.push((now, name));
            }
        }
        all
    }
}

/// The sizes offered besides what the monitor can show: a picture may be larger than it, or of another
/// shape.
const SIZES: [(u32, u32); 14] = [
    (1280, 720),
    (1280, 800),
    (1600, 900),
    (1920, 1080),
    (1920, 1200),
    (2560, 1080),
    (2560, 1440),
    (2560, 1600),
    (3440, 1440),
    (3840, 1080),
    (3840, 1600),
    (3840, 2160),
    (5120, 1440),
    (5120, 2160),
];

fn size(v: &str) -> Option<(u32, u32)> {
    let (w, h) = v.split_once(['x', 'X'])?;
    Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
}

/// A size with the name of its shape, where it is wider than most screens.
fn shape((w, h): (u32, u32)) -> String {
    let size = format!("{w} x {h}");
    match w as f32 / h.max(1) as f32 {
        r if r > 3.2 => fill("{} (Super Ultrawide)", &[&size]),
        r if r > 2.2 => fill("{} (Ultrawide)", &[&size]),
        _ => size,
    }
}

/// A number without needless zeros.
pub fn plain(n: f64) -> String {
    let t = format!("{n:.4}");
    t.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// A number of a row as the player counts it, and back.
fn counted(r: &Row, value: &str) -> Option<f64> {
    value.parse::<f64>().ok().map(|n| if r.share { (n * 10000.0).round() / 100.0 } else { n })
}

fn written(r: &Row, n: f64) -> String {
    plain(if r.share { n / 100.0 } else { n })
}

/// The number a row is at now, or the player's own that it had last, to begin with when they change it.
pub fn shown_number(r: &Row, values: Option<&Values>) -> Option<f64> {
    let values = values?;
    let own = r.own.as_ref().and_then(|o| o.key.as_ref()).and_then(|k| values.get(k)).and_then(|v| v.parse().ok());
    own.or_else(|| counted(r, values.get(r.id())?))
}

/// What a value is called.
pub fn called(r: &Row, value: &str) -> String {
    if let Some((_, n)) = r.choices.iter().find(|c| c.0 == value) {
        return say(n);
    }
    match (r.kind, counted(r, value)) {
        (Kind::FrameRate, Some(n)) if !r.offers.contains(&n) => fill("{} (Custom)", &[&plain(n)]),
        (Kind::Number | Kind::FrameRate, Some(n)) => r.named.get(&plain(n)).map_or_else(|| format!("{}{}", plain(n), r.unit), |t| say(t)),
        (Kind::Resolution, _) => size(value).map_or_else(|| value.to_owned(), shape),
        _ => value.to_owned(),
    }
}

/// The numbers a row offers, with the player's own at its place among them.
fn numbers(r: &Row, now: &str) -> Vec<(String, String)> {
    let mut l = r.offers.clone();
    if let Some(n) = counted(r, now).filter(|_| !r.choices.iter().any(|c| c.0 == now))
        && !l.iter().any(|o| (o - n).abs() < 0.005)
    {
        let falls = l.len() > 1 && l[0] > l[1];
        let at = l.iter().position(|o| if falls { *o < n } else { *o > n }).unwrap_or(l.len());
        l.insert(at, n);
    }
    l.iter().map(|n| written(r, *n)).map(|v| (v.clone(), called(r, &v))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn port(id: &str) -> Port {
        crate::catalog::load().into_iter().find(|p| p.id == id).unwrap()
    }

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("launcher-pc-{name}-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn only_the_value_that_changes_is_written() {
        let (port, dir) = (port("regaliant"), folder("lines"));
        let file = dir.join("pcsettings.txt");
        // As the game writes it, with a setting the launcher doesn't know and one that is there twice.
        let text = "# PC settings\nSetting_PC_Bloom = 0\nSetting_PC_New = 7\n\nSetting_PC_Vignette = 1\r\nSetting_PC_Upscaling = 0\nSetting_PC_MouseSensitivity = 1.25";
        std::fs::write(&file, text).unwrap();
        let v = read(&port, &dir);
        assert_eq!((v["Setting_PC_Bloom"].as_str(), v["Setting_PC_Vignette"].as_str(), v["Setting_PC_MouseSensitivity"].as_str(), v["Setting_PC_FrameLimit"].as_str()), ("0", "1", "1.25", "7"));
        write(&port, &dir, "Setting_PC_Vignette", "0").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text.replace("Vignette = 1", "Vignette = 0"));
        write(&port, &dir, "Setting_PC_FrameLimit", "2").unwrap();
        let now = std::fs::read_to_string(&file).unwrap();
        assert!(now.starts_with("# PC settings\nSetting_PC_Bloom = 0\nSetting_PC_New = 7\n\n") && now.contains("MouseSensitivity = 1.25\r\nSetting_PC_FrameLimit = 2"), "{now:?}");
        // Another file with ways of its own, and one that is a single line.
        let display = "# Display choices\nmonitor=\nresolution=\nrefresh=144\n";
        std::fs::write(dir.join("display.txt"), display).unwrap();
        write(&port, &dir, "monitor", r"\\.\DISPLAY2").unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("display.txt")).unwrap(), "# Display choices\nmonitor=\\\\.\\DISPLAY2\nresolution=\nrefresh=0\n");
        write(&port, &dir, "audio-device.txt", "{0.0.0.00000000}.{x}").unwrap();
        assert_eq!(read(&port, &dir)["audio-device.txt"], "{0.0.0.00000000}.{x}");
        // A file that isn't text is no settings file, and is kept.
        std::fs::write(&file, [0xff, 0xfe, 0x41, 0x00]).unwrap();
        write(&port, &dir, "Setting_PC_Bloom", "0").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "Setting_PC_Bloom = 0\n");
        assert!(beside(&file, "bak").is_file());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn sections_and_remarks_stay_as_they_are() {
        let (iss, dir) = (port("iss"), folder("sections"));
        let file = dir.join("settings.ini");
        let text = "# Second Son\n\n[display]\n# Window Mode.\nwindow = Exclusive\nhdr = off\n\n[graphics]\nbloom = 50\n\n[new]\nthing = 1\n";
        std::fs::write(&file, text).unwrap();
        let v = read(&iss, &dir);
        assert_eq!((v["display.window"].as_str(), v["display.hdr"].as_str(), v["graphics.bloom"].as_str(), v["display.v_sync"].as_str()), ("exclusive", "off", "50", "off"));
        write(&iss, &dir, "display.v_sync", "fast").unwrap();
        write(&iss, &dir, "graphics.bloom", "75").unwrap();
        write(&iss, &dir, "sound.volume", "40").unwrap();
        let want = text.replace("hdr = off\n", "hdr = off\nv_sync = fast\n").replace("bloom = 50", "bloom = 75") + "\n[sound]\nvolume = 40\n";
        assert_eq!(std::fs::read_to_string(&file).unwrap(), want);
        // The first of two lines counts here, and a remark behind a value stays.
        let tlg = port("tlg");
        let file = dir.join("settings.txt");
        std::fs::write(&file, "VSync=on   # as I like it\r\nvsync = off\r\ngame_dir = D:\\Games #1\r\n").unwrap();
        let v = read(&tlg, &dir);
        assert_eq!((v["vsync"].as_str(), v["game_dir"].as_str()), ("on", "D:\\Games #1"));
        write(&tlg, &dir, "vsync", "fast").unwrap();
        write(&tlg, &dir, "game_dir", "E:\\Other #2").unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "VSync=fast   # as I like it\r\nvsync = fast\r\ngame_dir = E:\\Other #2\r\n");
        // Reset leaves where the game is.
        assert!(reset(&tlg, &dir).unwrap() && beside(&file, "bak").is_file());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "game_dir = E:\\Other #2\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn presets_and_numbers_are_known_again() {
        let (iss, dir) = (port("iss"), folder("presets"));
        assert_eq!(read(&iss, &dir)["Quality Preset"], "game");
        write(&iss, &dir, "Quality Preset", "highest").unwrap();
        let v = read(&iss, &dir);
        assert_eq!((v["Quality Preset"].as_str(), v["graphics.shadow_distance"].as_str()), ("highest", "200"));
        write(&iss, &dir, "graphics.shadow_distance", "120").unwrap();
        let v = read(&iss, &dir);
        assert_eq!(v["Quality Preset"], "");
        let (pc, monitors) = (Pc::default(), []);
        let here = Here { values: &v, pc: &pc, monitors: &monitors, sounds: &[], files: &|_| false, there: &|_, _| None };
        let s = iss.settings.as_ref().unwrap();
        let of = |id: &str| here.offers(s, iss.row(id).unwrap());
        // The player's own number stands at its place.
        let l: Vec<String> = of("graphics.shadow_distance").into_iter().map(|o| o.1).collect();
        assert_eq!(l, ["50 %", "75 %", "100 % (Original)", "120 %", "150 %", "200 %", "250 %", "300 %"]);
        assert_eq!(of("Quality Preset").last().unwrap().1, "Custom");
        // What the card can't do isn't offered, and what does nothing says why.
        assert_eq!(of("graphics.upscaling").iter().map(|o| o.0.as_str()).collect::<Vec<_>>(), ["off"]);
        assert_eq!(here.idle(s, iss.row("graphics.upscaling_quality").unwrap()).as_deref(), Some("Only used with Upscaling."));
        assert_eq!(here.idle(s, iss.row("graphics.render_scale").unwrap()), None);
        // A share is written as a part of one.
        let des = port("regaliant");
        let v = read(&des, &dir);
        let here = Here { values: &v, ..here };
        let l = here.offers(des.settings.as_ref().unwrap(), des.row("Setting_PC_MouseSensitivity").unwrap());
        assert!(l.contains(&("0.7".into(), "70 %".into())) && l.contains(&("1".into(), "100 %".into())), "{l:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_file_of_an_earlier_regaliant_reads_as_the_new_one_reads_it() {
        let (port, dir) = (port("regaliant"), folder("older"));
        let old = "Setting_PC_AntiAliasing = 2\nSetting_PC_UpscaleMode = 3\nSetting_PC_FrameRateLimit = 2\nSetting_PC_UiSize = 1\nSetting_PC_GeometryDetail = 3\n";
        std::fs::write(dir.join("pcsettings.txt"), old).unwrap();
        let v = read(&port, &dir);
        let of = |id: &str| v[&format!("Setting_PC_{id}")].clone();
        assert_eq!([of("Upscaling"), of("UpscalingQuality"), of("Scale"), of("FrameLimit"), of("HudSize"), of("GeometryDetail"), of("VSync")], ["2", "3", "100", "7", "1", "4", "0"].map(String::from));
        assert_eq!(std::fs::read_to_string(dir.join("pcsettings.txt")).unwrap(), old);
        std::fs::write(dir.join("pcsettings.txt"), "Setting_PC_RenderScale = 6\nSetting_PC_AntiAliasing = 1\n").unwrap();
        let v = read(&port, &dir);
        let of = |id: &str| v[&format!("Setting_PC_{id}")].clone();
        assert_eq!([of("Upscaling"), of("Scale"), of("Smoothing"), of("FrameLimit")], ["0", "100", "0", "1"].map(String::from));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_version_has_its_own_settings_and_nothing_later() {
        let (now, dir) = (port("sotc"), folder("versions"));
        let of = |v: &str| now.as_of(&v.parse().unwrap());
        let (first, second, last) = (of("0.1.1"), of("0.1.4"), of("0.1.5"));
        let has = |p: &Port, k: &str| p.row(k).is_some();
        assert_eq!([has(&first, "auto_center_camera"), has(&second, "auto_center_camera"), has(&second, "foliage_shadows"), has(&last, "foliage_shadows")], [false, true, false, true]);
        let most = |p: &Port, k: &str| p.row(k).unwrap().choices.last().unwrap().1.clone();
        assert_eq!([most(&first, "detail"), most(&second, "detail"), most(&first, "foliage"), most(&last, "foliage")], ["200 %", "800 %", "170 %", "400 %"]);
        let presets = |p: &Port| p.row("Quality Preset").unwrap().choices.iter().map(|c| c.0.clone()).collect::<Vec<_>>();
        assert_eq!((presets(&second).len(), presets(&last).len()), (4, 5));
        // What one version writes the next one reads as what it was, and an old file has the line it lacks.
        for (p, more) in [(&second, false), (&last, true)] {
            write(p, &dir, "Quality Preset", "ultra").unwrap();
            let text = std::fs::read_to_string(dir.join("settings.txt")).unwrap();
            assert_eq!((text.contains("foliage_shadows"), read(p, &dir)["Quality Preset"].as_str()), (more, "ultra"));
        }
        std::fs::write(dir.join("settings.txt"), "detail = ultra\nshadows = ultra\nshadow_maps = 4096\nfoliage = ultra # as far as it goes\ntexture_filtering = 16x\n").unwrap();
        let v = read(&last, &dir);
        assert_eq!((v["Quality Preset"].as_str(), v["foliage_shadows"].as_str()), ("ultra", "pro"));
        write(&last, &dir, "foliage", "ps4").unwrap();
        assert_eq!(read(&last, &dir)["foliage_shadows"], "pro");
        // Regaliant's own row with three folders is there until the port takes any.
        let des = port("regaliant");
        let (old, new) = (des.as_of(&"0.3.2".parse().unwrap()), des.as_of(&"0.3.3".parse().unwrap()));
        let any = |p: &Port| p.keeps().unwrap().saves_setting.is_some();
        assert_eq!([has(&old, "Setting_PC_SaveFolder"), any(&old), has(&new, "Setting_PC_SaveFolder"), any(&new)], [true, false, false, true]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn more_than_one_generated_frame_takes_an_rtx_50() {
        assert!(["NVIDIA GeForce RTX 5090", "NVIDIA GeForce RTX 5060 Ti", "NVIDIA GeForce RTX 5070 Laptop GPU"].iter().all(|c| rtx_50(c)));
        assert!(!["NVIDIA GeForce RTX 4090", "AMD Radeon RX 6600", "NVIDIA RTX 5000 Ada Generation", "NVIDIA GeForce GTX 1060 6GB", ""].iter().any(|c| rtx_50(c)));
        let (des, dir) = (port("regaliant"), folder("generated"));
        let v = read(&des, &dir);
        let of = |card: &str| {
            let pc = Pc::guess(&[card.to_owned()], |_| true);
            let here = Here { values: &v, pc: &pc, monitors: &[], sounds: &[], files: &|_| true, there: &|_, _| None };
            here.offers(des.settings.as_ref().unwrap(), des.row("Setting_PC_FrameGeneration").unwrap()).len()
        };
        assert_eq!((of("NVIDIA GeForce RTX 4090"), of("NVIDIA GeForce RTX 5080")), (2, 4));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_a_program_says_of_the_pc_is_understood() {
        let pc = Pc::read("# What the game found\ndlss = file\nfsr = on\nxess = off\nrays = on\nreflex = on\nantilag = off\ncard = NVIDIA GeForce RTX 4090\nfirst = upscaler dlss\nfirst = shadows high\n", Some("first"));
        assert!(pc.known && pc.dlss && pc.fsr && !pc.xess && pc.rays && pc.reflex && !pc.anti_lag);
        assert_eq!((pc.cards.len(), pc.first.len(), pc.first[1].1.as_str()), (1, 2, "high"));
        assert!(Pc::read("dlss = off\nrtx = on\n", None).dlss && Pc::read("dlss = failed\n", None).dlss && !Pc::read("", None).known);
        let pc = Pc::guess(&["NVIDIA GeForce RTX 2070 with Max-Q Design".into()], |f| f.contains("libxess"));
        assert!(pc.dlss && pc.reflex && pc.xess && !pc.fsr && !pc.anti_lag);
    }
}
