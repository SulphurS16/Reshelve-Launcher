//! Every text the launcher shows, in the player's language. English fills in for what a language
//! doesn't have yet.

use std::sync::RwLock;

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use unic_langid::LanguageIdentifier;

use crate::branding::LANGUAGES;

struct Texts {
    code: &'static str,
    chosen: FluentBundle<FluentResource>,
    english: FluentBundle<FluentResource>,
}

static TEXTS: RwLock<Option<Texts>> = RwLock::new(None);

fn bundle(code: &str) -> FluentBundle<FluentResource> {
    let id: LanguageIdentifier = code.parse().unwrap_or_default();
    let mut b = FluentBundle::new_concurrent(vec![id]);
    // Marks around filled-in words are for mixed writing directions, which no language here needs.
    b.set_use_isolating(false);
    if let Some((_, text)) = LANGUAGES.iter().find(|(c, _)| *c == code) {
        let file = FluentResource::try_new((*text).to_owned()).unwrap_or_else(|(file, errors)| {
            log::warn!("{} parts of the {code} texts can't be read", errors.len());
            file
        });
        _ = b.add_resource(file);
    }
    b
}

/// The languages there are, by code, each with its own name for itself.
pub fn languages() -> Vec<(&'static str, String)> {
    LANGUAGES
        .iter()
        .map(|(code, _)| {
            let b = bundle(code);
            (*code, b.get_message("language-name").and_then(|m| m.value()).map(|p| b.format_pattern(p, None, &mut Vec::new()).into_owned()).unwrap_or_else(|| (*code).to_owned()))
        })
        .collect()
}

/// The language that fits best, such as `pt-BR` for `pt-PT` when there is no closer one.
fn nearest(wanted: &str) -> &'static str {
    let first = |c: &str| c.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase();
    let same = LANGUAGES.iter().find(|(c, _)| c.eq_ignore_ascii_case(&wanted.replace('_', "-")));
    same.or_else(|| LANGUAGES.iter().find(|(c, _)| first(c) == first(wanted))).map_or("en", |(c, _)| c)
}

/// Switches to a language, or to the system's when none is named.
pub fn choose(code: Option<&str>) {
    let wanted = code.map(str::to_owned).or_else(sys_locale::get_locale).unwrap_or_else(|| "en".into());
    let code = nearest(&wanted);
    log::info!("language {code}");
    *TEXTS.write().unwrap() = Some(Texts { code, chosen: bundle(code), english: bundle("en") });
}

/// The language in use, such as `en`.
pub fn language() -> &'static str {
    TEXTS.read().unwrap().as_ref().map_or("en", |t| t.code)
}

/// Whether there is a text with this name.
pub fn has(key: &str) -> bool {
    bundle("en").has_message(key)
}

/// A text by its name in the language files.
pub fn tr(key: &str) -> String {
    tr_with(key, &[])
}

/// A text with words filled in.
pub fn tr_with(key: &str, words: &[(&str, &str)]) -> String {
    if TEXTS.read().unwrap().is_none() {
        choose(Some("en"));
    }
    let texts = TEXTS.read().unwrap();
    let Some(texts) = texts.as_ref() else { return key.to_owned() };
    let mut args = FluentArgs::new();
    for (k, v) in words {
        // Numbers go in as numbers, so each language's plural rules see them.
        args.set(*k, v.parse::<f64>().map_or_else(|_| FluentValue::from(*v), FluentValue::from));
    }
    for b in [&texts.chosen, &texts.english] {
        if let Some(pattern) = b.get_message(key).and_then(|m| m.value()) {
            return b.format_pattern(pattern, Some(&args), &mut Vec::new()).into_owned();
        }
    }
    log::warn!("no text named {key}");
    key.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(code: &str) -> Vec<(String, String)> {
        let text = LANGUAGES.iter().find(|(c, _)| *c == code).unwrap().1;
        assert!(FluentResource::try_new(text.to_owned()).is_ok(), "{code} has a line Fluent can't read");
        text.lines().filter(|l| !l.starts_with('#') && !l.starts_with(' ')).filter_map(|l| l.split_once(" = ")).map(|(k, v)| (k.to_owned(), v.to_owned())).collect()
    }

    #[test]
    fn every_language_follows_the_rules_and_has_every_text() {
        let english = entries("en");
        assert!(english.len() > 10);
        for (code, _) in LANGUAGES {
            let own = entries(code);
            for (key, value) in &own {
                assert!(!value.contains([':', ';', '：', '；']), "{code} {key} has a colon or a semicolon");
                assert!(english.iter().any(|(k, _)| k == key), "{code} has {key}, English doesn't");
            }
            for (key, _) in &english {
                assert!(own.iter().any(|(k, _)| k == key), "{code} has no {key}");
            }
        }
    }

    #[test]
    fn the_nearest_language_is_found() {
        assert_eq!(nearest("en-GB"), "en");
        assert_eq!(nearest("xx-YY"), "en");
    }
}
