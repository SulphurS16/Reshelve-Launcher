//! Every text the launcher shows, in the player's language. The program knows its own by short names,
//! which `i18n/launcher.txt` gives their English. The other languages have them by the English, together
//! with what the ports call their settings (`words`). English fills in for what a language doesn't have.

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::branding::WORDS;
use crate::words;

const OWN: &str = include_str!("../../../i18n/launcher.txt");

/// The languages, English first and then in the order they are offered, each by its own name.
const LANGUAGES: [(&str, &str); 20] = [
    ("en", "English"),
    ("de", "Deutsch"),
    ("fr", "Français"),
    ("it", "Italiano"),
    ("es", "Español (España)"),
    ("es-419", "Español (Latinoamérica)"),
    ("pt", "Português (Portugal)"),
    ("pt-BR", "Português (Brasil)"),
    ("nl", "Nederlands"),
    ("da", "Dansk"),
    ("fi", "Suomi"),
    ("no", "Norsk"),
    ("sv", "Svenska"),
    ("pl", "Polski"),
    ("tr", "Türkçe"),
    ("ru", "Русский"),
    ("ja", "日本語"),
    ("ko", "한국어"),
    ("zh-TW", "繁體中文"),
    ("zh-CN", "简体中文"),
];

static NOW: AtomicUsize = AtomicUsize::new(0);

fn own() -> &'static HashMap<&'static str, &'static str> {
    static ALL: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    ALL.get_or_init(|| OWN.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once(" = ")).collect())
}

/// The languages there are, by code, each with its own name for itself.
pub fn languages() -> impl Iterator<Item = (&'static str, &'static str)> {
    LANGUAGES.iter().copied().filter(|(c, _)| *c == "en" || WORDS.iter().any(|(w, _)| w == c))
}

/// The language that fits best a system's, such as `de` for `de-AT`.
fn nearest(wanted: &str) -> usize {
    let mut parts = wanted.split(['-', '_', '.']).map(str::to_ascii_lowercase);
    let first = parts.next().unwrap_or_default();
    let rest: Vec<String> = parts.collect();
    let is = |l: &[&str]| rest.iter().any(|r| l.contains(&r.as_str()));
    let code = match first.as_str() {
        "zh" if is(&["tw", "hk", "mo", "hant"]) => "zh-TW",
        "zh" => "zh-CN",
        "pt" if is(&["br"]) => "pt-BR",
        "es" if !rest.is_empty() && !is(&["es"]) => "es-419",
        "nb" | "nn" => "no",
        c => c,
    };
    LANGUAGES.iter().position(|(c, _)| *c == code && languages().any(|(l, _)| l == code)).unwrap_or(0)
}

/// Switches to a language, or to the system's when none is named.
pub fn choose(code: Option<&str>) {
    let own = code.and_then(|c| LANGUAGES.iter().position(|(l, _)| l.eq_ignore_ascii_case(c)));
    let n = own.unwrap_or_else(|| nearest(&sys_locale::get_locale().unwrap_or_default()));
    log::info!("language {}", LANGUAGES[n].0);
    NOW.store(n, Ordering::Relaxed);
}

/// The language in use, such as `en`.
pub fn language() -> &'static str {
    LANGUAGES[NOW.load(Ordering::Relaxed)].0
}

/// A text by the program's name for it.
pub fn tr(key: &str) -> String {
    tr_with(key, &[])
}

/// A text with words filled in, each by its name.
pub fn tr_with(key: &str, with: &[(&str, &str)]) -> String {
    let Some(english) = own().get(key) else {
        log::warn!("no text named {key}");
        return key.to_owned();
    };
    let (plain, names) = unnamed(english);
    let values: Vec<&str> = names.iter().map(|n| with.iter().find(|(k, _)| k == n).map_or("", |(_, v)| v)).collect();
    words::fill(&plain, &values)
}

/// A text with `{}` for each of its named places, and the names.
fn unnamed(text: &str) -> (String, Vec<&str>) {
    let (mut out, mut names, mut rest) = (String::new(), Vec::new(), text);
    while let Some((before, after)) = rest.split_once('{') {
        let (name, after) = after.split_once('}').unwrap_or((after, ""));
        out.push_str(before);
        out.push_str("{}");
        names.push(name);
        rest = after;
    }
    out.push_str(rest);
    (out, names)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_is_on_the_list_and_follows_the_rules() {
        assert!(own().len() > 100);
        for (key, text) in own() {
            assert!(!text.contains([':', ';']), "{key} has a colon or a semicolon");
            let (plain, _) = unnamed(text);
            assert!(words::known(&plain), "{key}: {plain:?} isn't in i18n/en.txt");
        }
        assert_eq!(WORDS.len() + 1, LANGUAGES.len());
        assert!(WORDS.iter().all(|(c, _)| LANGUAGES.iter().any(|(l, _)| l == c)));
    }

    /// Every text the program asks for by name is there.
    #[test]
    fn every_name_the_window_uses_has_a_text() {
        fn walk(folder: &std::path::Path, found: &mut Vec<String>) {
            for e in std::fs::read_dir(folder).unwrap().flatten() {
                let path = e.path();
                if path.is_dir() {
                    walk(&path, found);
                } else if path.extension().is_some_and(|x| x == "rs") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    for call in ["tr(\"", "tr_with(\""] {
                        found.extend(text.match_indices(call).filter(|(i, _)| !text[..*i].ends_with(|c: char| c.is_alphanumeric() || c == '_')).map(|(i, c)| text[i + c.len()..].split('"').next().unwrap().to_owned()));
                    }
                }
            }
        }
        let mut found = Vec::new();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../app/src"), &mut found);
        assert!(found.len() > 50);
        let missing: Vec<&String> = found.iter().filter(|k| !own().contains_key(k.as_str())).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn the_nearest_language_is_found() {
        let of = |l: &str| LANGUAGES[nearest(l)].0;
        assert_eq!([of("en-GB"), of("de-AT"), of("pt_BR.UTF-8"), of("pt-PT"), of("es-MX"), of("es-ES"), of("zh-Hant-TW"), of("zh-CN"), of("nb-NO"), of("xx-YY")], ["en", "de", "pt-BR", "pt", "es-419", "es", "zh-TW", "zh-CN", "no", "en"]);
        assert_eq!(unnamed("{done} of {total}"), ("{} of {}".into(), vec!["done", "total"]));
    }
}
