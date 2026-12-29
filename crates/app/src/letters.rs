//! Letters the launcher's own font doesn't have, such as Japanese ones, out of the system's fonts. They are those
//! of the language in use, since the same sign looks different in Chinese and in Japanese, and as bold as the
//! words around them.

use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use egui::epaint::text::{FallbackRequest, FontInsert, FontPriority, FontProvider, InsertFontFamily, VariationCoords};
use egui::{FontData, FontFamily};
use fontique::{
    Attributes, Collection, CollectionOptions, FallbackKey, FontStyle, FontWeight, FontWidth, GenericFamily, Language, QueryFamily, QueryStatus, Script, SourceCache, SourceCacheOptions,
};
use unicode_script::UnicodeScript;

/// The system's fonts. Reading which there are takes a while, so a PC does it only when some are needed.
enum Fonts {
    Unread,
    Reading(JoinHandle<(Collection, SourceCache)>),
    Read(Box<(Collection, SourceCache)>),
}

static FONTS: Mutex<Fonts> = Mutex::new(Fonts::Unread);

/// Starts reading the system's fonts, ahead of the first letter that needs one.
pub fn prepare() {
    let mut fonts = FONTS.lock().unwrap_or_else(PoisonError::into_inner);
    if matches!(*fonts, Fonts::Unread) {
        *fonts = Fonts::Reading(std::thread::spawn(read));
    }
}

fn read() -> (Collection, SourceCache) {
    let since = std::time::Instant::now();
    let all = Collection::new(CollectionOptions { shared: false, system_fonts: true });
    log::debug!("reading the system's fonts took {:?}", since.elapsed());
    (all, SourceCache::new(SourceCacheOptions::default()))
}

/// Uses the letters of a language from now on.
pub fn install(ctx: &egui::Context, language: &str) {
    // Simplified Chinese goes by Singapore, as fontique takes the mainland's for any Chinese signs.
    const ALL: [(&str, &str); 4] = [("ja", "ja"), ("ko", "ko"), ("zh-TW", "zh-TW"), ("zh-CN", "zh-SG")];
    let mut order: Vec<Language> = ALL.iter().filter(|(l, _)| *l == language).chain(ALL.iter().filter(|(l, _)| *l != language)).filter_map(|(_, tag)| Language::parse(tag).ok()).collect();
    order.shrink_to_fit();
    if ALL.iter().any(|(l, _)| *l == language) {
        prepare();
    }
    ctx.set_font_providers(vec![Arc::new(Letters(order))]);
}

/// The languages whose signs come first.
struct Letters(Vec<Language>);

impl FontProvider for Letters {
    fn font_for(&self, request: &FallbackRequest<'_>) -> Option<FontInsert> {
        let sign = request.cluster.chars().next()?;
        let mut fonts = FONTS.lock().unwrap_or_else(PoisonError::into_inner);
        let all = loop {
            *fonts = match std::mem::replace(&mut *fonts, Fonts::Unread) {
                Fonts::Read(f) => {
                    *fonts = Fonts::Read(f);
                    let Fonts::Read(f) = &mut *fonts else { return None };
                    break f;
                }
                Fonts::Reading(thread) => Fonts::Read(Box::new(thread.join().ok()?)),
                Fonts::Unread => Fonts::Read(Box::new(read())),
            };
        };
        let (collection, cache) = &mut **all;
        let weight = match request.family {
            FontFamily::Name(n) if &**n == "bold" => 700.0,
            FontFamily::Name(n) if &**n == "medium" => 500.0,
            _ => 400.0,
        };
        // Signs that belong to no script, such as the Japanese full stop, are in the fonts with Chinese signs.
        let han = Script::from_bytes(*b"Hani");
        let script = match sign.script() {
            unicode_script::Script::Common | unicode_script::Script::Inherited | unicode_script::Script::Unknown => han,
            s => Script::parse(s.short_name()).ok()?,
        };
        let found = self.0.iter().find_map(|language| {
            let mut query = collection.query(cache);
            query.set_attributes(Attributes::new(FontWidth::NORMAL, FontStyle::Normal, FontWeight::new(weight)));
            query.set_fallbacks(FallbackKey::new(script, (script == han).then_some(language)));
            query.set_families([GenericFamily::SystemUi, GenericFamily::SansSerif, GenericFamily::Emoji].map(QueryFamily::Generic).into_iter().filter(|_| sign.script() == unicode_script::Script::Common));
            let mut found = None;
            query.matches_with(|f| {
                if f.charmap().and_then(|m| m.map(sign)).is_some_and(|g| g != 0) {
                    found = Some(f.clone());
                    QueryStatus::Stop
                } else {
                    QueryStatus::Continue
                }
            });
            found
        })?;
        let name = format!("{} {} {weight}", collection.family_name(found.family.0).unwrap_or_default(), found.family.1);
        log::debug!("{sign:?} is from {name}");
        let mut data = FontData::from_blob(found.blob.into_raw_parts().0, found.index);
        data.tweak.coords = VariationCoords::new(found.synthesis.variation_settings().iter().map(|(t, v)| (t.to_be_bytes(), *v)));
        Some(FontInsert { name, data, families: vec![InsertFontFamily { family: request.family.clone(), priority: FontPriority::Lowest }] })
    }
}
