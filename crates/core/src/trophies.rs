//! The trophies of a PS4 game, out of the player's own copy. Their pictures are plain, their names are
//! encrypted and open only with the trophy key of a PS4, which the player has to have. The launcher never
//! brings one along, never shows it again and never writes it into a log.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use aes::Aes128;
use aes::cipher::{BlockDecrypt as _, BlockEncrypt as _, KeyInit as _};

use crate::achievements::Grade;

pub const SET: &str = "sce_sys/trophy/trophy00.trp";

/// A PS4's trophy key.
#[derive(Clone, PartialEq, Eq)]
pub struct Key([u8; 16]);

/// Never its digits, wherever it might be written.
impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Key")
    }
}

/// Reads a key out of what a player typed or pasted: 32 digits from 0 to F, in one piece or several, or as
/// `0x21, 0xF4` and so on.
pub fn read_key(text: &str) -> Option<Key> {
    let bare = text.replace("0x", " ").replace("0X", " ");
    let words: Vec<&str> = bare.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let hex = |w: &str| w.bytes().all(|b| b.is_ascii_hexdigit());
    // Words such as `Trophy key` may stand before it.
    let digits = words.iter().find(|w| w.len() == 32 && hex(w)).map(|w| (*w).to_owned()).or_else(|| {
        let runs = words.split(|w| !hex(w)).map(<[&str]>::concat);
        runs.into_iter().find(|r| r.len() == 32)
    })?;
    let byte = |i: usize| u8::from_str_radix(&digits[2 * i..2 * i + 2], 16).ok();
    let mut key = [0; 16];
    for (i, b) in key.iter_mut().enumerate() {
        *b = byte(i)?;
    }
    Some(Key(key))
}

/// The key as the ports keep it, in a file of its own.
pub fn load(path: &Path) -> Option<Key> {
    read_key(&std::fs::read_to_string(path).ok()?)
}

pub fn keep(path: &Path, key: &Key) -> io::Result<()> {
    let digits: String = key.0.iter().map(|b| format!("{b:02X}")).collect();
    crate::files::write_whole(path, format!("{digits}\r\n").as_bytes())
}

/// A file inside the set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    pub from: usize,
    pub long: usize,
}

/// The set's own list: a word that says what it is, how many there are at 0x10, and from 0x60 on 64 bytes
/// for each with its name, where it is and how long.
pub fn entries(set: &[u8]) -> Option<Vec<Entry>> {
    let number = |b: &[u8]| b.iter().fold(0u64, |n, b| n << 8 | u64::from(*b));
    if set.get(..4)? != [0xdc, 0xa2, 0x4d, 0x00] {
        return None;
    }
    let count = number(set.get(0x10..0x14)?) as usize;
    let one = |i: usize| {
        let e = set.get(0x60 + i * 64..0x60 + (i + 1) * 64)?;
        let name = String::from_utf8_lossy(e[..32].split(|b| *b == 0).next()?).to_ascii_uppercase();
        let (from, long) = (usize::try_from(number(&e[32..40])).ok()?, usize::try_from(number(&e[40..48])).ok()?);
        (from.checked_add(long)? <= set.len()).then_some(Entry { name, from, long })
    };
    (0..count.min(2048)).map(one).collect()
}

/// The key of one set: its number in the console's network, encrypted with the PS4's own.
fn of_set(key: &Key, number: &str) -> Aes128 {
    let mut block = [0u8; 16];
    block[..number.len().min(16)].copy_from_slice(&number.as_bytes()[..number.len().min(16)]);
    let mut block = block.into();
    Aes128::new(&key.0.into()).encrypt_block(&mut block);
    Aes128::new(&block)
}

/// Decrypts so many blocks of a file. Its first 16 bytes are what the first block is mixed with.
fn decrypt(key: &Aes128, file: &[u8], blocks: usize) -> Vec<u8> {
    let mut before = file.get(..16).unwrap_or_default();
    let mut out = Vec::new();
    for b in file.get(16..).unwrap_or_default().chunks_exact(16).take(blocks) {
        let mut block = aes::Block::clone_from_slice(b);
        key.decrypt_block(&mut block);
        out.extend(block.iter().zip(before).map(|(a, b)| a ^ b));
        before = b;
    }
    out
}

fn is_text(b: &[u8]) -> bool {
    let b = b.strip_prefix(b"\xef\xbb\xbf").unwrap_or(b);
    b.starts_with(b"<!--Sce-Np-T") || b.starts_with(b"<?xml") || b.starts_with(b"<trophyconf")
}

/// The set's number, which the game's own files name. Without them each one there can be is tried on the
/// first block, which takes a moment.
fn number(set: &[u8], entries: &[Entry], folders: &[PathBuf], key: &Key) -> Option<Aes128> {
    let e = entries.iter().find(|e| e.name == "TROPCONF.ESFM").or_else(|| entries.iter().find(|e| e.name.ends_with(".ESFM")))?;
    let file = &set[e.from..e.from + e.long];
    let fits = |n: &str| Some(of_set(key, n)).filter(|k| is_text(&decrypt(k, file, 1)));
    let named = folders.iter().find_map(|f| std::fs::read(f.join("sce_sys/npbind.dat")).ok());
    let own = named.and_then(|b| {
        let at = b.windows(12).position(|w| w.starts_with(b"NPWR") && w[4..9].iter().all(u8::is_ascii_digit) && w[9] == b'_')?;
        fits(&String::from_utf8_lossy(&b[at..at + 12]))
    });
    own.or_else(|| (0..100_000).find_map(|n| fits(&format!("NPWR{n:05}_00"))))
}

/// Whether a key opens the names of a game's trophies.
pub fn fits(folders: &[PathBuf], key: &Key) -> Option<bool> {
    let set = folders.iter().find_map(|f| std::fs::read(f.join(SET)).ok())?;
    let entries = entries(&set)?;
    Some(number(&set, &entries, folders, key).is_some())
}

/// What a trophy is called and what it asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct About {
    pub name: String,
    pub detail: String,
    pub grade: Grade,
    pub hidden: bool,
}

/// The console's numbers for the languages of the texts, `TROP_04.ESFM` for the German ones.
const LANGUAGES: [(&str, u32); 28] = [
    ("ja", 0),
    ("en", 1),
    ("fr", 2),
    ("es-419", 20),
    ("es", 3),
    ("de", 4),
    ("it", 5),
    ("nl", 6),
    ("pt-BR", 17),
    ("pt", 7),
    ("ru", 8),
    ("ko", 9),
    ("zh-TW", 10),
    ("zh-CN", 11),
    ("fi", 12),
    ("sv", 13),
    ("da", 14),
    ("no", 15),
    ("pl", 16),
    ("en-GB", 18),
    ("tr", 19),
    ("ar", 21),
    ("fr-CA", 22),
    ("cs", 23),
    ("hu", 24),
    ("el", 25),
    ("ro", 26),
    ("th", 27),
];

/// All of a set's names, in a language or else the one the game was made in.
pub fn open(set: &[u8], entries: &[Entry], folders: &[PathBuf], key: &Key, language: &str) -> Option<BTreeMap<u32, About>> {
    let key = number(set, entries, folders, key)?;
    let text = |name: &str| {
        let e = entries.iter().find(|e| e.name == name)?;
        let b = decrypt(&key, &set[e.from..e.from + e.long], usize::MAX);
        is_text(&b).then(|| String::from_utf8_lossy(&b).trim_end_matches(|c: char| c != '>').to_owned())
    };
    let own = LANGUAGES.iter().find(|(c, _)| *c == language).and_then(|(_, n)| text(&format!("TROP_{n:02}.ESFM")));
    let words = own.or_else(|| text("TROP.ESFM"))?;
    let about = text("TROPCONF.ESFM").unwrap_or_default();
    let grades: BTreeMap<u32, (Grade, bool)> = tags(&about, "trophy").filter_map(|(a, _)| Some((attribute(a, "id")?.parse().ok()?, (Grade::read(&attribute(a, "ttype")?), attribute(a, "hidden").as_deref() == Some("yes"))))).collect();
    let all: BTreeMap<u32, About> = tags(&words, "trophy")
        .filter_map(|(a, inside)| {
            let id = attribute(a, "id")?.parse().ok()?;
            let (grade, hidden) = grades.get(&id).copied().unwrap_or((Grade::Bronze, false));
            let of = |t: &str| tags(inside, t).next().map(|(_, t)| plain(t)).unwrap_or_default();
            Some((id, About { name: of("name"), detail: of("detail"), grade, hidden }))
        })
        .collect();
    Some(all).filter(|a| !a.is_empty())
}

/// Every `<name ...>inside</name>` of a text, with what stands in the tag. One that closes itself has nothing
/// inside.
fn tags<'a>(text: &'a str, name: &'a str) -> impl Iterator<Item = (&'a str, &'a str)> {
    let mut rest = text;
    std::iter::from_fn(move || {
        loop {
            let at = rest.find('<')?;
            let after = &rest[at + 1..];
            let Some(found) = after.strip_prefix(name).filter(|t| t.starts_with([' ', '>', '/', '\t', '\r', '\n'])) else {
                rest = after;
                continue;
            };
            let end = found.find('>')?;
            let tag = &found[..end];
            if let Some(tag) = tag.strip_suffix('/') {
                rest = &found[end + 1..];
                return Some((tag, ""));
            }
            let close = format!("</{name}>");
            let inside = &found[end + 1..];
            let long = inside.find(&close)?;
            rest = &inside[long + close.len()..];
            return Some((tag, &inside[..long]));
        }
    })
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    let at = tag.find(&format!("{name}=\""))? + name.len() + 2;
    Some(tag[at..].split('"').next()?.to_owned())
}

fn plain(text: &str) -> String {
    text.trim().replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&")
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn encrypt(key: &Aes128, text: &str) -> Vec<u8> {
        let mut bytes = text.as_bytes().to_vec();
        bytes.resize(bytes.len().next_multiple_of(16), 0);
        let mut out = vec![7u8; 16];
        for b in bytes.chunks_exact(16) {
            let before = out[out.len() - 16..].to_vec();
            let mut block = aes::Block::clone_from_slice(&b.iter().zip(before).map(|(a, b)| a ^ b).collect::<Vec<_>>());
            key.encrypt_block(&mut block);
            out.extend_from_slice(&block);
        }
        out
    }

    /// A made-up set of three in the shape of a game's own.
    pub fn made_up_set(key: &Key, number: &str) -> Vec<u8> {
        let k = of_set(key, number);
        let conf = "<!--Sce-Np-Trophy-Signature: 0--><trophyconf><trophy id=\"000\" hidden=\"no\" ttype=\"P\" /><trophy id=\"001\" hidden=\"yes\" ttype=\"B\"/><trophy id=\"002\" hidden=\"no\" ttype=\"S\"/></trophyconf>";
        let words = |a: &str, b: &str, d: &str| format!("<!--Sce-Np-Trophy-Signature: 0--><trophyconf><title-name>T</title-name><trophy id=\"000\"><name>{a}</name><detail>{d}</detail></trophy><trophy id=\"001\"><name>{b}</name><detail>{d}</detail></trophy><trophy id=\"002\"><name>{a}</name><detail>{d}</detail></trophy></trophyconf>");
        let mut files = vec![("TROPCONF.ESFM".to_owned(), encrypt(&k, conf)), ("TROP.ESFM".to_owned(), encrypt(&k, &words("First", "Second &amp; last", "Do it"))), ("TROP_04.ESFM".to_owned(), encrypt(&k, &words("Erste", "Zweite &amp; letzte", "Tu es")))];
        files.extend((0..3).map(|n| (format!("TROP{n:03}.PNG"), format!("picture {n}").into_bytes())));
        let mut out = vec![0u8; 0x60];
        out[..4].copy_from_slice(&[0xdc, 0xa2, 0x4d, 0x00]);
        out[0x10..0x14].copy_from_slice(&(files.len() as u32).to_be_bytes());
        let (mut at, mut data) = (0x60 + files.len() * 64, Vec::new());
        for (n, b) in &files {
            let mut e = [0u8; 64];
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
    fn a_key_is_read_however_it_is_written() {
        let one = read_key("00112233445566778899aabbccddeeff").unwrap();
        for t in ["Trophy key: 00112233 44556677 8899AABB CCDDEEFF", "0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF", " 00-11-22-33-44-55-66-77-88-99-aa-bb-cc-dd-ee-ff "] {
            assert!(read_key(t).as_ref() == Some(&one), "{t}");
        }
        assert!(read_key("0011").is_none() && read_key("not a key at all").is_none());
        assert_eq!(format!("{one:?}"), "Key");
    }

    #[test]
    fn only_the_right_key_fits() {
        let root = std::env::temp_dir().join(format!("launcher-trophy-key-{}", std::process::id()));
        std::fs::create_dir_all(root.join("sce_sys/trophy")).unwrap();
        let (key, other) = (read_key(&"12".repeat(16)).unwrap(), read_key(&"13".repeat(16)).unwrap());
        std::fs::write(root.join(SET), made_up_set(&key, "NPWR12345_00")).unwrap();
        std::fs::write(root.join("sce_sys/npbind.dat"), b"....NPWR12345_00....").unwrap();
        let folders = [root.clone()];
        assert_eq!((fits(&folders, &key), fits(&folders, &other), fits(&[], &key)), (Some(true), Some(false), None));
        keep(&root.join("trophy-key.txt"), &key).unwrap();
        assert!(load(&root.join("trophy-key.txt")) == Some(key));
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The names of a real game's trophies, with a real key. Both are only named to it, and it only says how
    /// many names there are: `TROPHY_KEY=<file> TROPHY_GAME=<folder> cargo test real_set -- --ignored`.
    #[test]
    #[ignore = "wants a player's own key and game"]
    fn a_real_set_opens() {
        let path = |name: &str| PathBuf::from(std::env::var_os(name).expect("a path"));
        let key = load(&path("TROPHY_KEY")).expect("a key");
        let folders = crate::game_files::parts(&path("TROPHY_GAME"));
        assert_eq!(fits(&folders, &key), Some(true));
        assert_eq!(fits(&folders, &read_key(&"0123456789abcdef".repeat(2)).unwrap()), Some(false));
        let home = folders.iter().find(|f| f.join(SET).is_file()).expect("a set");
        let set = std::fs::read(home.join(SET)).unwrap();
        let entries = entries(&set).unwrap();
        for language in ["en", "de", "ja"] {
            let all = open(&set, &entries, &folders, &key, language).unwrap();
            assert!(all.values().all(|a| !a.name.is_empty()));
            println!("{language}: {} names", all.len());
        }
    }
}
