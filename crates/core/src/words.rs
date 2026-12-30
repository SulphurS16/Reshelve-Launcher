//! Every text in the player's language, by its English: what the ports' own launchers call things and the
//! launcher's own (`text`). `i18n/<language>.txt` has a line for each, the English one, a tab and the other
//! language's. `{}` stands for what changes in it, and where a language has it the other way round, `{2}` for
//! the second one. Technical names such as V-Sync stay English in every language.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::branding::WORDS;
use crate::text;

/// Every text there is, a line each.
const ENGLISH: &str = include_str!("../../../i18n/en.txt");

/// Names that are the same in every language.
const SAME: [&str; 14] = [
    "NVIDIA DLSS",
    "AMD FSR",
    "Intel XeSS",
    "NVIDIA Reflex",
    "Reflex + Boost",
    "AMD Anti-Lag 2",
    "Xbox",
    "PlayStation",
    "Sonic / Atmos",
    "Num",
    "Esc",
    "Tab",
    "nits",
    "View",
];

fn english() -> impl Iterator<Item = &'static str> {
    ENGLISH.lines().filter(|l| !l.is_empty() && !l.starts_with('#'))
}

/// A text with `{}` for each number in it, and the numbers. `150 % (Original)` is `{} % (Original)`.
fn pattern(text: &str) -> (String, Vec<&str>) {
    let (mut out, mut numbers, mut rest) = (String::new(), Vec::new(), text);
    while let Some(at) = rest.find(|c: char| c.is_ascii_digit()) {
        let end = rest[at..].find(|c: char| !c.is_ascii_digit()).map_or(rest.len(), |n| at + n);
        out.push_str(&rest[..at]);
        out.push_str("{}");
        numbers.push(&rest[at..end]);
        rest = &rest[end..];
    }
    out.push_str(rest);
    (out, numbers)
}

/// Whether a text of a port's entry can be said in every language.
pub fn known(text: &str) -> bool {
    let plain = !text.contains(|c: char| c.is_ascii_lowercase()) || pattern(text).0.trim_matches(['{', '}', ' ', 'x', 'p']).is_empty();
    plain || SAME.contains(&text) || english().any(|l| l == text) || english().any(|l| l == pattern(text).0)
}

fn table(code: &str) -> Option<&'static HashMap<&'static str, &'static str>> {
    static ALL: OnceLock<HashMap<&'static str, HashMap<&'static str, &'static str>>> = OnceLock::new();
    ALL.get_or_init(|| WORDS.iter().map(|(code, text)| (*code, text.lines().filter_map(|l| l.split_once('\t')).collect())).collect()).get(code)
}

/// Puts something in for each `{}`, one after the other, and the second one for `{2}`.
fn put(text: &str, with: &[&str]) -> String {
    let (mut out, mut rest, mut next) = (String::new(), text, 0);
    while let Some((before, after)) = rest.split_once('{') {
        let (which, after) = after.split_once('}').unwrap_or(("", after));
        let at = which.parse::<usize>().map_or(next, |n| n.saturating_sub(1));
        out.push_str(before);
        out.push_str(with.get(at).copied().unwrap_or_default());
        (rest, next) = (after, next + 1);
    }
    out.push_str(rest);
    out
}

/// A text without what tells it from another one that is the same in English: `Home|page`, as there is a key
/// of that name too.
fn shown(english: &str) -> &str {
    english.split_once('|').map_or(english, |(text, _)| text)
}

/// A text in the player's language, English where it has none.
pub fn say(english: &str) -> String {
    let Some(words) = table(text::language()) else { return shown(english).to_owned() };
    if let Some(t) = words.get(english) {
        return (*t).to_owned();
    }
    let english = shown(english);
    let (pattern, numbers) = pattern(english);
    words.get(pattern.as_str()).map_or_else(|| english.to_owned(), |t| put(t, &numbers))
}

/// The same with something put in for each `{}`.
pub fn fill(english: &str, with: &[&str]) -> String {
    put(&say(english), with)
}

/// A line one of the ports' programs said, which has names and numbers in it already.
pub fn heard(line: &str) -> String {
    let Some(words) = table(text::language()) else { return line.to_owned() };
    if let Some(t) = words.get(line) {
        return (*t).to_owned();
    }
    let mut patterns: Vec<(&str, &str)> = words.iter().filter(|(e, _)| e.contains("{}") && e.contains(char::is_alphabetic)).map(|(e, t)| (*e, *t)).collect();
    // The one that says most of itself comes first.
    patterns.sort_by_key(|(e, _)| (std::cmp::Reverse(e.len()), *e));
    patterns.iter().find_map(|(e, t)| Some(put(t, &taken(e, line)?))).unwrap_or_else(|| line.to_owned())
}

/// What stands in a line where the pattern has `{}`.
fn taken<'a>(pattern: &str, line: &'a str) -> Option<Vec<&'a str>> {
    let parts: Vec<&str> = pattern.split("{}").collect();
    let mut rest = line.strip_prefix(parts[0])?;
    let mut out = Vec::new();
    for (i, p) in parts[1..].iter().enumerate() {
        let last = i + 2 == parts.len();
        let at = if last { rest.len().checked_sub(p.len()).filter(|at| rest.is_char_boundary(*at) && &rest[*at..] == *p)? } else { rest.find(p)? };
        if at == 0 {
            return None;
        }
        out.push(&rest[..at]);
        rest = &rest[at + p.len()..];
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_names_find_their_places() {
        assert_eq!(pattern("150 % (Original)"), ("{} % (Original)".into(), vec!["150"]));
        assert!(known("16:9") && known("2x") && known("HDR") && known("1920 x 1080") && known("NVIDIA DLSS") && !known("Nobody says this"));
        assert_eq!(taken("Update {} is missing. Put it in a folder named {}.", "Update 1.07 is missing. Put it in a folder named CUSA00004-patch."), Some(vec!["1.07", "CUSA00004-patch"]));
        assert_eq!(taken("{} is missing.", "eboot.bin is damaged."), None);
        assert_eq!(put("{} von {}", &["1", "2"]), "1 von 2");
        assert_eq!(put("{2}{1}日", &["29", "12月"]), "12月29日");
        assert_eq!((shown("Home|page"), shown("Home"), known("Home|page")), ("Home", "Home", true));
    }

    /// The places in a text that are filled in, by their numbers.
    fn places(text: &str) -> Vec<usize> {
        let mut found: Vec<usize> = text.split('{').skip(1).enumerate().map(|(i, p)| p.split_once('}').map_or(0, |(n, _)| if n.is_empty() { i + 1 } else { n.parse().unwrap_or(0) })).collect();
        found.sort_unstable();
        found
    }

    /// Every language has every text, as many things are put into it, and none has a colon or a semicolon.
    #[test]
    fn every_language_has_every_text() {
        let mut bad = Vec::new();
        for (code, text) in WORDS {
            let own: HashMap<&str, &str> = text.lines().filter_map(|l| l.split_once('\t')).collect();
            assert_eq!(own.len(), text.lines().filter(|l| !l.trim().is_empty()).count(), "{code} has a line without a tab, or one twice");
            for e in english() {
                match own.get(e) {
                    None => bad.push(format!("{code} has no {e:?}")),
                    Some(t) if t.trim() != *t || t.is_empty() || t.contains([':', ';', '：', '；']) || places(t) != places(e) => bad.push(format!("{code}: {e:?} is {t:?}")),
                    _ => {}
                }
            }
            bad.extend(own.keys().filter(|k| !english().any(|e| e == **k)).map(|k| format!("{code} has {k:?}, English doesn't")));
        }
        assert!(bad.is_empty(), "{} are wrong\n{}", bad.len(), bad.iter().take(80).cloned().collect::<Vec<_>>().join("\n"));
    }
}
