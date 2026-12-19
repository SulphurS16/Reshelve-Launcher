//! Numbers, times and troubles in the player's words.

use launcher_core::achievements::Grade;
use launcher_core::catalog::Port;
use launcher_core::engine::Done;
use launcher_core::game_files::Wrong;
use launcher_core::pc_settings::is_text;
use launcher_core::saves::Why;
use launcher_core::text::{tr, tr_with};
use launcher_core::trouble::Trouble;

pub fn size(bytes: u64) -> String {
    let mb = bytes as f64 / f64::from(1 << 20);
    if mb >= 1000.0 {
        let gb = mb / 1024.0;
        tr_with("gigabytes", &[("n", &if gb >= 100.0 { format!("{gb:.0}") } else { format!("{gb:.1}") })])
    } else if mb < 0.95 {
        tr_with("kilobytes", &[("n", &format!("{:.0}", (mb * 1024.0).max(1.0)))])
    } else {
        tr_with("megabytes", &[("n", &format!("{:.0}", mb.max(1.0)))])
    }
}

pub fn trouble(t: &Trouble, port: &Port) -> String {
    match t {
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
        Trouble::NotThere => tr_with("trouble-not-there", &[("port", &port.port)]),
        Trouble::Copy(Wrong::NotThere) => tr_with("copy-not-there", &[("game", &port.game)]),
        Trouble::Copy(Wrong::OtherGame) => tr("copy-other-game"),
        Trouble::Copy(Wrong::OtherVersion) => tr("copy-other-version"),
        Trouble::Copy(Wrong::NotWhole) => tr("copy-not-whole"),
        Trouble::Copy(Wrong::Locked) => tr("copy-locked"),
        Trouble::CannotStart => tr("cannot-start"),
        Trouble::Ended(code) => tr(port.starts().and_then(|s| s.ends.get(&code.to_string())).map_or("ended-error", String::as_str)),
        Trouble::NoSaves => tr("trouble-no-saves"),
        Trouble::NoSavesThere => tr("trouble-no-saves-there"),
        Trouble::Cancelled => String::new(),
    }
}

pub fn done(d: Done) -> String {
    tr(match d {
        Done::BackedUp => "done-backed-up",
        Done::Restored => "done-restored",
        Done::SettingsReset => "done-settings-reset",
        Done::ImportWaits => "done-import-waits",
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

/// A choice of a game's setting, which is a name in the language files or shown as it is.
pub fn choice(word: &str) -> String {
    if is_text(word) { tr(&format!("pc-choice-{word}")) } else { word.to_owned() }
}

/// The colour of a cup, for the two looks.
pub fn cup(g: Grade, dark: bool) -> egui::Color32 {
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
        assert_eq!((size(500), size(3 << 10), size(5 << 20), size(3 << 30)), ("1 KB".into(), "3 KB".into(), "5 MB".into(), "3.0 GB".into()));
    }
}
