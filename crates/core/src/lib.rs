//! Everything of the launcher that isn't drawing.

pub mod achievements;
pub mod archive;
pub mod asks;
pub mod branding;
pub mod catalog;
pub mod download;
pub mod engine;
pub mod files;
pub mod find;
pub mod discord;
pub mod dlss;
pub mod ended;
pub mod game_files;
pub mod github;
pub mod graphics;
pub mod install;
pub mod keys;
pub mod library;
pub mod log;
pub mod moving;
pub mod net;
pub mod news;
pub mod noted;
pub mod notes;
pub mod own_update;
pub mod package;
pub mod pc_settings;
pub mod saves;
pub mod settings;
pub mod sfo;
pub mod shortcuts;
pub mod shots;
pub mod star;
pub mod steam;
pub mod swap;
pub mod text;
pub mod times;
pub mod trophies;
pub mod trouble;
pub mod version;
pub mod whole;
pub mod words;

pub use launcher_platform as platform;

/// The time of day on the player's own clock, such as `14.05`. No colon in any text.
pub fn time_of_day(seconds: i64) -> Option<String> {
    let t = jiff::Timestamp::from_second(seconds).ok()?.to_zoned_datetime(jiff::tz::TimeZone::system());
    Some(format!("{:02}.{:02}", t.hour(), t.minute()))
}

/// A day on the player's own calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Day {
    /// How many days ago it was, as the calendar counts them. Yesterday is 1 even a minute after midnight.
    pub ago: i32,
    pub day: i8,
    pub month: i8,
    pub year: i16,
    /// Whether it lies in this year.
    pub this_year: bool,
}

pub fn now() -> i64 {
    jiff::Timestamp::now().as_second()
}

pub fn day_of(seconds: i64) -> Option<Day> {
    let zone = jiff::tz::TimeZone::system();
    let day = |s: i64| Some(jiff::Timestamp::from_second(s).ok()?.to_zoned_datetime(zone.clone()).date());
    let (then, today) = (day(seconds)?, day(now())?);
    let ago = today.since(then).ok()?.get_days();
    Some(Day { ago, day: then.day(), month: then.month(), year: then.year(), this_year: then.year() == today.year() })
}
