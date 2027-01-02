//! Numbers, times and troubles in the player's words.

use launcher_core::achievements::Grade;
use launcher_core::catalog::{GameKind, Port};
use launcher_core::engine::Done;
use launcher_core::saves::Why;
use launcher_core::text::{self, tr, tr_with};
use launcher_core::trouble::Trouble;
use launcher_core::words;

pub fn size(bytes: u64) -> String {
    let mb = bytes as f64 / f64::from(1 << 20);
    if mb >= 1000.0 {
        let gb = mb / 1024.0;
        tr_with("gigabytes", &[("n", &if gb >= 100.0 { format!("{gb:.0}") } else { decimal(gb) })])
    } else if mb < 0.95 {
        tr_with("kilobytes", &[("n", &format!("{:.0}", (mb * 1024.0).max(1.0)))])
    } else {
        tr_with("megabytes", &[("n", &format!("{:.0}", mb.max(1.0)))])
    }
}

/// A number with one place behind the point, if it says anything, and the point as the language has it.
fn decimal(n: f64) -> String {
    let t = format!("{n:.1}");
    let t = t.strip_suffix(".0").unwrap_or(&t);
    if ["en", "ja", "ko", "zh-CN", "zh-TW", "es-419"].contains(&text::language()) { t.to_owned() } else { t.replace('.', ",") }
}

/// The same for the launcher's own update.
pub fn own_trouble(t: &Trouble) -> String {
    if *t == Trouble::CannotStart { tr("trouble-own-update") } else { general(t).unwrap_or_default() }
}

pub fn trouble(t: &Trouble, port: &Port) -> String {
    general(t).unwrap_or_else(|| of_port(t, port))
}

/// What can go wrong with the launcher itself as with any port.
fn general(t: &Trouble) -> Option<String> {
    Some(match t {
        Trouble::Offline => tr("trouble-offline"),
        Trouble::Busy(None) => tr("trouble-busy"),
        Trouble::Busy(Some(until)) => match launcher_core::time_of_day(*until) {
            Some(time) => tr_with("trouble-busy-until", &[("time", &time)]),
            None => tr("trouble-busy"),
        },
        Trouble::NoRelease => tr("trouble-no-release"),
        Trouble::NoSpace(0) => tr("trouble-no-space"),
        Trouble::NoSpace(more) => tr_with("trouble-no-space-by", &[("size", &size(*more))]),
        Trouble::NotGenuine => tr("trouble-not-genuine"),
        Trouble::BadDownload => tr("trouble-bad-download"),
        Trouble::CannotWrite => tr("trouble-cannot-write"),
        Trouble::Running => tr("trouble-running"),
        Trouble::SteamOpen => tr("trouble-steam-open"),
        Trouble::Cancelled => String::new(),
        _ => return None,
    })
}

fn of_port(t: &Trouble, port: &Port) -> String {
    match t {
        Trouble::NotThere => tr_with("trouble-not-there", &[("port", &port.port)]),
        // A copy may have a thousand files missing. The first few say enough.
        Trouble::Copy(said) => said.iter().take(4).map(|l| words::heard(l)).collect::<Vec<_>>().join(" "),
        Trouble::ProgramGone(program, _) => tr_with("trouble-program-gone", &[("file", program)]),
        Trouble::CannotStart => tr("cannot-start"),
        Trouble::Ended(code) => port.starts().and_then(|s| s.ends.get(&code.to_string())).map_or_else(|| tr("ended-error"), |e| words::say(e)),
        Trouble::NoSaves => tr("trouble-no-saves"),
        Trouble::NoSavesThere => tr(if port.console() == GameKind::Ps5 { "trouble-no-saves-ps5" } else { "trouble-no-saves-ps4" }),
        Trouble::SavesLocked => tr("trouble-saves-locked"),
        Trouble::SavesFull => tr("trouble-saves-full"),
        Trouble::SavesGone(folder) => tr_with("trouble-saves-gone", &[("folder", &folder.display().to_string())]),
        Trouble::NoCopy => tr("trouble-no-copy"),
        Trouble::BadPlace => tr("trouble-bad-place"),
        Trouble::NoKey => tr("trouble-no-key"),
        Trouble::OtherKey => tr("trouble-other-key"),
        _ => String::new(),
    }
}

pub fn done(d: &Done) -> String {
    tr(match d {
        Done::BackedUp => "done-backed-up",
        Done::Restored => "done-restored",
        Done::SettingsReset => "done-settings-reset",
        Done::KeysReset => "done-keys-reset",
        Done::ImportWaits => "done-import-waits",
        Done::Imported(n) => return tr_with("done-imported", &[("n", &n.to_string())]),
        Done::SavesMoved => "done-saves-moved",
        Done::GameFound(version) => return tr_with("game-found", &[("version", version)]),
        Done::GameWhole => "done-game-whole",
        Done::GameThere => "done-game-there",
        Done::ShadersReady => "done-shaders-ready",
        Done::DlssReady => "done-dlss-ready",
        Done::Suited(card) => return tr_with("done-suited", &[("card", card)]),
        Done::KeyKept => "done-key-kept",
        Done::CacheMoved => "done-cache-moved",
        Done::InSteam => "done-steam",
        Done::Updated(version) => return tr_with("done-updated", &[("version", &version.to_string())]),
    })
}

pub fn why(w: Why) -> String {
    tr(match w {
        Why::ByHand => "why-by-hand",
        Why::BeforeUpdate => "why-before-update",
        Why::BeforeRestore => "why-before-restore",
        Why::BeforeImport => "why-before-import",
        Why::ByGame => "why-by-game",
    })
}

/// How long something went on, such as `12 h` or `3 h 20 min`.
pub fn duration(seconds: i64) -> String {
    let minutes = seconds / 60;
    let (h, m) = (minutes / 60, minutes % 60);
    if minutes < 1 {
        tr("under-a-minute")
    } else if h == 0 {
        tr_with("minutes", &[("n", &m.to_string())])
    } else if h >= 10 || m == 0 {
        // Nobody counts the minutes of a hundred hours.
        tr_with("hours", &[("n", &h.to_string())])
    } else {
        tr_with("hours-and-minutes", &[("h", &h.to_string()), ("m", &m.to_string())])
    }
}

/// A day such as `Today`, `16 December` or `16 December 2025`.
pub fn day(seconds: i64) -> String {
    let Some(d) = launcher_core::day_of(seconds) else { return String::new() };
    match d.ago {
        0 => tr("today"),
        1 => tr("yesterday"),
        _ => {
            let (day, month, year) = (d.day.to_string(), tr(&format!("month-{}", d.month)), d.year.to_string());
            if d.this_year { tr_with("day-and-month", &[("day", &day), ("month", &month)]) } else { tr_with("day-month-year", &[("day", &day), ("month", &month), ("year", &year)]) }
        }
    }
}

/// A day with the time of day, such as `Today 14.05`.
pub fn moment(seconds: i64) -> String {
    format!("{} {}", day(seconds), launcher_core::time_of_day(seconds).unwrap_or_default())
}

pub fn last_played(seconds: i64) -> String {
    match launcher_core::day_of(seconds).map(|d| d.ago) {
        Some(0) => tr("last-played-today"),
        Some(1) => tr("last-played-yesterday"),
        _ => tr_with("last-played-on", &[("day", &day(seconds))]),
    }
}

/// The colour of a cup, for the two looks. A plain one where its kind isn't known.
pub fn cup(g: Option<Grade>, dark: bool) -> egui::Color32 {
    let Some(g) = g else { return crate::theme::p().dim };
    let (on_dark, on_light) = match g {
        Grade::Platinum => ((150, 203, 238), (46, 118, 168)),
        Grade::Gold => ((240, 196, 92), (163, 112, 4)),
        Grade::Silver => ((196, 204, 216), (104, 114, 130)),
        Grade::Bronze => ((214, 140, 94), (158, 84, 36)),
    };
    let (r, g, b) = if dark { on_dark } else { on_light };
    egui::Color32::from_rgb(r, g, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_said_shortly() {
        for (seconds, said) in [(0, "Under a minute"), (59, "Under a minute"), (60, "1 min"), (3599, "59 min"), (3600, "1 h"), (12_000, "3 h 20 min"), (43_500, "12 h")] {
            assert_eq!(duration(seconds), said);
        }
        let now = launcher_core::now();
        assert!(moment(now).starts_with("Today ") && moment(now).contains('.') && !moment(now).contains(':'));
        assert_eq!(day(now - 400 * 86_400).split(' ').count(), 3);
        assert_eq!((size(500), size(3 << 10), size(5 << 20), size(3 << 30)), ("1 KB".into(), "3 KB".into(), "5 MB".into(), "3 GB".into()));
    }
}
