//! Achievements as the port keeps them on the player's PC: what is unlocked and when comes from the
//! port's own record, names, texts and pictures from the player's own copy of the game, read there
//! each time and never shipped.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use crate::catalog::{self, GameKind};
use crate::game_files::{Files, Own};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Grade {
    Platinum,
    Gold,
    Silver,
    Bronze,
}

/// A piece of a file in the player's copy.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Piece {
    pub copy: PathBuf,
    pub file: &'static str,
    pub from: u64,
    pub long: usize,
}

impl Piece {
    pub fn read(&self) -> io::Result<Vec<u8>> {
        Files::open(&self.copy)?.read(self.file, self.from, self.long)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Achievement {
    pub id: u32,
    pub name: String,
    pub detail: String,
    pub grade: Grade,
    /// The game keeps it secret until it is unlocked.
    pub hidden: bool,
    /// When it was unlocked, in seconds since 1970.
    pub at: Option<i64>,
    /// How far it is, and how far it has to go, where that is counted.
    pub progress: Option<(i64, i64)>,
    pub icon: Option<Piece>,
}

/// All of them, in the game's own order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Achievements(pub Vec<Achievement>);

impl Achievements {
    pub fn unlocked(&self) -> usize {
        self.0.iter().filter(|a| a.at.is_some()).count()
    }

    /// The unlocked ones first, the newest of them at the top, then the others in the game's order.
    pub fn newest_first(&self) -> Vec<&Achievement> {
        let mut all: Vec<&Achievement> = self.0.iter().collect();
        // Those unlocked in the same moment stay in order, the greater one first.
        all.sort_by_key(|a| (a.at.is_none(), std::cmp::Reverse(a.at), a.at.map(|_| a.grade)));
        all
    }
}

/// The port's record: `trophy <number> <time>` and `stat <number> <value>`, a line each.
#[derive(Debug, Default, PartialEq)]
struct Record {
    unlocked: BTreeMap<u32, i64>,
    counted: BTreeMap<u32, i64>,
}

fn record(text: &str) -> Record {
    let mut r = Record::default();
    for l in text.lines() {
        let words: Vec<&str> = l.split_whitespace().collect();
        if let [what, id, value] = words[..]
            && let (Ok(id), Ok(value)) = (id.parse(), value.parse())
        {
            match what {
                "trophy" => _ = r.unlocked.insert(id, value),
                "stat" => _ = r.counted.insert(id, value),
                _ => {}
            }
        }
    }
    r
}

/// Everything about a game's achievements, with its texts in a language such as `de` or `pt-BR`.
/// None while the player's copy isn't there to say what they are.
pub fn read(a: &catalog::Achievements, player: &Path, own: &Own, language: &str) -> Option<Achievements> {
    let Own::Here(copy) = own else { return None };
    let kept = record(&std::fs::read_to_string(player.join(&a.file)).unwrap_or_default());
    let set = match a.kind {
        GameKind::Ps5 => ps5(copy, &kept, language),
    };
    set.inspect_err(|e| log::warn!("the achievements can't be read: {e}")).ok()
}

/// The set a PS5 game carries: an archive of two lists and a picture for each achievement.
const PS5_SET: &str = "sce_sys/trophy2/trophy00.ucp";
const ENTRY: usize = 64;
const FIRST: usize = 96;

fn ps5(copy: &Path, kept: &Record, language: &str) -> io::Result<Achievements> {
    let bad = |why: &str| io::Error::new(io::ErrorKind::InvalidData, why.to_owned());
    let mut files = Files::open(copy)?;
    let head = files.read(PS5_SET, 0, FIRST)?;
    let count = head.get(0x10..0x14).map(|b| u32::from_be_bytes(b.try_into().unwrap()) as usize).filter(|n| (1..=4096).contains(n)).ok_or_else(|| bad("the set has no list"))?;
    let list = files.read(PS5_SET, FIRST as u64, count * ENTRY)?;
    let whole = files.size(PS5_SET).unwrap_or(0);
    let mut inside: BTreeMap<String, (u64, usize)> = BTreeMap::new();
    for e in list.chunks_exact(ENTRY) {
        let name = String::from_utf8_lossy(&e[..32]).trim_end_matches('\0').to_owned();
        let number = |at: usize| u64::from_be_bytes(e[at..at + 8].try_into().unwrap());
        let (from, long) = (number(32), number(40));
        if long <= 16 << 20 && from.checked_add(long).is_some_and(|end| end <= whole) {
            inside.insert(name, (from, long as usize));
        }
    }
    let mut json = |name: &str| -> io::Result<serde_json::Value> {
        let (from, long) = *inside.get(name).ok_or_else(|| bad(name))?;
        serde_json::from_slice(&files.read(PS5_SET, from, long)?).map_err(io::Error::other)
    };
    let set = json("tropconf.json")?;
    let there: Vec<&str> = inside.keys().filter_map(|n| n.strip_prefix("tropmeta_")?.strip_suffix(".json")).collect();
    let texts = json(&format!("tropmeta_{}.json", nearest(language, &there).ok_or_else(|| bad("the set has no texts"))?))?;
    // Numbers are written as text in these lists.
    let number = |v: &serde_json::Value| v.as_i64().or_else(|| v.as_str()?.parse().ok());
    let words: BTreeMap<i64, (&str, &str)> = texts["metadata"]["trophyMetadata"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| Some((number(&t["id"])?, (t["name"].as_str()?, t["detail"].as_str().unwrap_or("")))))
        .collect();
    let all = set["trophies"].as_array().ok_or_else(|| bad("the set is empty"))?.iter().filter_map(|t| {
        let id = u32::try_from(number(&t["id"])?).ok()?;
        let (name, detail) = *words.get(&i64::from(id))?;
        let goal = &t["unlockCondition"];
        let progress = number(&goal["targetValue"]).filter(|n| *n > 1).and_then(|target| {
            let now = kept.counted.get(&u32::try_from(number(&goal["udsStatId"])?).ok()?).copied().unwrap_or(0);
            Some((now.clamp(0, target), target))
        });
        Some(Achievement {
            id,
            name: name.to_owned(),
            detail: detail.to_owned(),
            grade: match t["grade"].as_str() {
                Some("P") => Grade::Platinum,
                Some("G") => Grade::Gold,
                Some("S") => Grade::Silver,
                _ => Grade::Bronze,
            },
            hidden: t["hidden"].as_bool().unwrap_or(false),
            at: kept.unlocked.get(&id).copied(),
            progress,
            icon: inside.get(&format!("trop{id:04}.png")).map(|(from, long)| Piece { copy: copy.to_path_buf(), file: PS5_SET, from: *from, long: *long }),
        })
    });
    let all: Vec<Achievement> = all.collect();
    if all.is_empty() { Err(bad("the set is empty")) } else { Ok(Achievements(all)) }
}

/// The closest of the languages that are there, and English when there is none close.
fn nearest<'a>(wanted: &str, there: &[&'a str]) -> Option<&'a str> {
    let first = |l: &str| l.split('-').next().unwrap_or("").to_ascii_lowercase();
    let same = |l: &&&str| l.eq_ignore_ascii_case(wanted);
    // Chinese is told apart by its script here and by its country elsewhere, and plain English is the
    // one these games were written in.
    let script = match wanted {
        "en" => "en-US",
        "zh-CN" | "zh-SG" | "zh" => "zh-Hans",
        "zh-TW" | "zh-HK" => "zh-Hant",
        _ => "",
    };
    there.iter().find(same).or_else(|| there.iter().find(|l| **l == script)).or_else(|| there.iter().find(|l| first(l) == first(wanted))).or_else(|| there.iter().find(|l| **l == "en-US")).or_else(|| there.first()).copied()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A made-up set in the shape of a game's own.
    pub fn made_up_set(files: &[(&str, &[u8])]) -> Vec<u8> {
        let mut out = vec![0u8; FIRST];
        out[0x10..0x14].copy_from_slice(&(files.len() as u32).to_be_bytes());
        let mut at = FIRST + files.len() * ENTRY;
        let mut data = Vec::new();
        for (n, b) in files {
            let mut e = [0u8; ENTRY];
            e[..n.len()].copy_from_slice(n.as_bytes());
            e[32..40].copy_from_slice(&(at as u64).to_be_bytes());
            e[40..48].copy_from_slice(&(b.len() as u64).to_be_bytes());
            out.extend(e);
            data.extend_from_slice(b);
            at += b.len();
        }
        out.extend(data);
        out
    }

    #[test]
    fn a_set_and_the_ports_record_fit_together() {
        let root = std::env::temp_dir().join(format!("launcher-achievements-{}", std::process::id()));
        let (copy, player) = (root.join("copy"), root.join("player"));
        std::fs::create_dir_all(copy.join("sce_sys/trophy2")).unwrap();
        std::fs::create_dir_all(&player).unwrap();
        let conf = br#"{"trophies":[{"id":"0000","hidden":false,"grade":"P"},{"id":"0001","hidden":true,"grade":"B","unlockCondition":{"udsStatId":"192","targetValue":"1"}},{"id":"0002","grade":"G","unlockCondition":{"udsStatId":"7","targetValue":"22"}},{"id":"0003","grade":"S"}]}"#;
        let words = |w: &str| format!(r#"{{"metadata":{{"trophyMetadata":[{{"id":"0000","name":"{w} all","detail":"d"}},{{"id":"0001","name":"{w} one","detail":""}},{{"id":"0002","name":"{w} many","detail":""}},{{"id":"0003","name":"{w} last","detail":""}}]}}}}"#);
        let (english, german) = (words("The"), words("Die"));
        let set = made_up_set(&[("tropconf.json", conf), ("tropmeta_en-US.json", english.as_bytes()), ("tropmeta_de-DE.json", german.as_bytes()), ("trop0001.png", b"a picture")]);
        std::fs::write(copy.join(PS5_SET), set).unwrap();
        std::fs::write(player.join("achievements.txt"), "# a remark\ntrophy 1 1797053486\ntrophy 3 1797053999\nstat 7 30\nstat nonsense\n").unwrap();
        let a = catalog::Achievements { kind: GameKind::Ps5, file: "achievements.txt".into() };
        let own = Own::Here(copy.clone());
        let got = read(&a, &player, &own, "en").unwrap();
        assert_eq!((got.0.len(), got.unlocked()), (4, 2));
        assert_eq!(got.newest_first().iter().map(|x| x.id).collect::<Vec<_>>(), [3, 1, 0, 2]);
        assert_eq!((got.0[1].name.as_str(), got.0[1].hidden, got.0[1].at), ("The one", true, Some(1_797_053_486)));
        assert_eq!((got.0[2].progress, got.0[2].grade), (Some((22, 22)), Grade::Gold));
        assert_eq!(got.0[1].icon.as_ref().unwrap().read().unwrap(), b"a picture");
        assert_eq!(read(&a, &player, &own, "de").unwrap().0[0].name, "Die all");
        assert_eq!(read(&a, &player, &own, "ja").unwrap().0[0].name, "The all");
        assert_eq!(read(&a, &player, &Own::NotChosen, "en"), None);
        std::fs::write(copy.join(PS5_SET), b"too short").unwrap();
        assert_eq!(read(&a, &player, &own, "en"), None);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(nearest("pt-BR", &["en-US", "pt-PT", "pt-BR"]), Some("pt-BR"));
        assert_eq!(nearest("zh-TW", &["en-US", "zh-Hans", "zh-Hant"]), Some("zh-Hant"));
    }
}
