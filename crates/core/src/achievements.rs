//! Achievements as the port keeps them on the player's PC: what is unlocked and when comes from the
//! port's own record, names, texts and pictures from the player's own copy of the game, read there
//! each time and never shipped.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use crate::catalog::{self, GameKind};
use crate::game_files::{Files, Own, parts};
use crate::trophies;
use crate::words::{fill, say};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Grade {
    Platinum,
    Gold,
    Silver,
    Bronze,
}

impl Grade {
    /// By the letter the sets have for it.
    pub fn read(letter: &str) -> Grade {
        match letter {
            "P" => Grade::Platinum,
            "G" => Grade::Gold,
            "S" => Grade::Silver,
            _ => Grade::Bronze,
        }
    }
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
    /// Not known of a PS4 game without the player's trophy key.
    pub grade: Option<Grade>,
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
        all.sort_by_key(|a| (a.at.is_none(), std::cmp::Reverse(a.at), a.at.and(a.grade)));
        all
    }
}

/// The port's record: `trophy <number> <time>` and `stat <number> <value>`, a line each. Some ports write
/// `<number> <time>`, or the number alone where the time isn't known.
#[derive(Debug, Default, PartialEq)]
struct Record {
    unlocked: BTreeMap<u32, i64>,
    counted: BTreeMap<u32, i64>,
}

fn record(text: &str) -> Record {
    let mut r = Record::default();
    for l in text.lines() {
        let words: Vec<&str> = l.split_whitespace().collect();
        match words[..] {
            [id] => _ = id.parse().map(|id| r.unlocked.entry(id).or_insert(0)),
            [id, at] if !matches!(id, "trophy" | "stat") => _ = id.parse().ok().zip(at.parse().ok()).map(|(id, at)| r.unlocked.insert(id, at)),
            _ => {}
        }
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

/// The port's record in its folders. `*` in its name stands for anything, such as a release's number, and
/// the one written last counts.
fn file_of(a: &catalog::Achievements, player: &Path, saves: &Path) -> PathBuf {
    let path = match a.file.strip_prefix("{saves}/") {
        Some(f) => saves.join(f),
        None => player.join(&a.file),
    };
    if !a.file.contains('*') {
        return path;
    }
    let pattern = [path.file_name().unwrap_or_default().to_string_lossy().into_owned()];
    let found = std::fs::read_dir(path.parent().unwrap_or(player)).into_iter().flatten().flatten().filter(|e| crate::package::belongs(&pattern, &e.file_name().to_string_lossy()));
    found.max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok()).map_or(path, |e| e.path())
}

/// Everything about a game's achievements, with its texts in a language such as `de` or `pt-BR`.
/// None while the player's copy isn't there to say what they are. `key` opens the names of a PS4 game's.
pub fn read(a: &catalog::Achievements, player: &Path, saves: &Path, own: &Own, key: Option<&trophies::Key>, language: &str) -> Option<Achievements> {
    let Own::Here(copy) = own else { return None };
    let kept = record(&std::fs::read_to_string(file_of(a, player, saves)).unwrap_or_default());
    let set = match a.kind {
        GameKind::Ps5 => ps5(copy, &kept, language),
        GameKind::Ps4 => ps4(copy, &kept, key, language),
    };
    set.inspect_err(|e| log::warn!("the achievements can't be read: {e}")).ok()
}

/// The set a PS4 game carries: plain pictures, and texts that open with the player's own trophy key. Without
/// it the achievements have a number instead of a name.
fn ps4(copy: &Path, kept: &Record, key: Option<&trophies::Key>, language: &str) -> io::Result<Achievements> {
    let folders = parts(copy);
    let home = folders.iter().find(|f| f.join(trophies::SET).is_file()).ok_or(io::ErrorKind::NotFound)?;
    let set = std::fs::read(home.join(trophies::SET))?;
    let entries = trophies::entries(&set).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "the set has no list"))?;
    let about = key.and_then(|k| trophies::open(&set, &entries, &folders, k, language));
    let pictures: BTreeMap<u32, (u64, usize)> = entries.iter().filter_map(|e| Some((e.name.strip_prefix("TROP")?.strip_suffix(".PNG")?.parse().ok()?, (e.from as u64, e.long)))).collect();
    let ids: Vec<u32> = about.as_ref().map_or_else(|| pictures.keys().copied().collect(), |a| a.keys().copied().collect());
    let all: Vec<Achievement> = ids
        .into_iter()
        .map(|id| {
            let known = about.as_ref().and_then(|a| a.get(&id));
            Achievement {
                id,
                name: known.map_or_else(|| fill("Trophy {}", &[&(id + 1).to_string()]), |k| k.name.clone()),
                detail: known.map(|k| k.detail.clone()).unwrap_or_default(),
                grade: known.map(|k| k.grade),
                hidden: known.is_some_and(|k| k.hidden),
                at: kept.unlocked.get(&id).copied(),
                progress: None,
                icon: pictures.get(&id).map(|(from, long)| Piece { copy: home.clone(), file: trophies::SET, from: *from, long: *long }),
            }
        })
        .collect();
    if all.is_empty() { Err(io::Error::new(io::ErrorKind::InvalidData, "the set is empty")) } else { Ok(Achievements(all)) }
}

/// What stands beside a name that isn't known.
pub fn why_no_name() -> String {
    say("Its name needs your PS4 trophy key.")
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
            grade: Some(Grade::read(t["grade"].as_str().unwrap_or(""))),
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
    fn a_ps4_set_opens_with_the_players_key() {
        let root = std::env::temp_dir().join(format!("launcher-trophies-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&root);
        let (copy, saves) = (root.join("CUSA08809"), root.join("saves"));
        std::fs::create_dir_all(copy.join("sce_sys/trophy")).unwrap();
        std::fs::create_dir_all(&saves).unwrap();
        let key = trophies::read_key("00112233 44556677 8899AABB CCDDEEFF").unwrap();
        std::fs::write(copy.join(trophies::SET), trophies::tests::made_up_set(&key, "NPWR00007_00")).unwrap();
        std::fs::write(saves.join("trophies-CUSA08809.txt"), "1 1797053486\n2\n").unwrap();
        let a = catalog::Achievements { kind: GameKind::Ps4, file: "{saves}/trophies-*.txt".into(), key: Some("trophy-key.txt".into()), hidden: None };
        let own = Own::Here(copy);
        let all = read(&a, &root, &saves, &own, None, "en").unwrap().0;
        assert_eq!((all.len(), all[1].name.as_str(), all[1].at, all[2].at, all[1].grade), (3, "Trophy 2", Some(1_797_053_486), Some(0), None));
        assert_eq!(all[1].icon.as_ref().unwrap().read().unwrap(), b"picture 1");
        let all = read(&a, &root, &saves, &own, Some(&key), "de").unwrap().0;
        assert_eq!((all[1].name.as_str(), all[1].detail.as_str(), all[1].grade, all[1].hidden, all[0].grade), ("Zweite & letzte", "Tu es", Some(Grade::Bronze), true, Some(Grade::Platinum)));
        assert_eq!(read(&a, &root, &saves, &own, Some(&key), "ja").unwrap().0[1].name, "Second & last");
        std::fs::remove_dir_all(&root).unwrap();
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
        let a = catalog::Achievements { kind: GameKind::Ps5, file: "achievements.txt".into(), key: None, hidden: None };
        let own = Own::Here(copy.clone());
        let read = |own: &Own, language: &str| read(&a, &player, &player, own, None, language);
        let got = read(&own, "en").unwrap();
        assert_eq!((got.0.len(), got.unlocked()), (4, 2));
        assert_eq!(got.newest_first().iter().map(|x| x.id).collect::<Vec<_>>(), [3, 1, 0, 2]);
        assert_eq!((got.0[1].name.as_str(), got.0[1].hidden, got.0[1].at), ("The one", true, Some(1_797_053_486)));
        assert_eq!((got.0[2].progress, got.0[2].grade), (Some((22, 22)), Some(Grade::Gold)));
        assert_eq!(got.0[1].icon.as_ref().unwrap().read().unwrap(), b"a picture");
        assert_eq!(read(&own, "de").unwrap().0[0].name, "Die all");
        assert_eq!(read(&own, "ja").unwrap().0[0].name, "The all");
        assert_eq!(read(&Own::NotChosen, "en"), None);
        std::fs::write(copy.join(PS5_SET), b"too short").unwrap();
        assert_eq!(read(&own, "en"), None);
        std::fs::remove_dir_all(&root).unwrap();
        assert_eq!(nearest("pt-BR", &["en-US", "pt-PT", "pt-BR"]), Some("pt-BR"));
        assert_eq!(nearest("zh-TW", &["en-US", "zh-Hans", "zh-Hant"]), Some("zh-Hant"));
    }
}
