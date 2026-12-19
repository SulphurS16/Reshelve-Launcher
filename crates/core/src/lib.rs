//! Everything of the launcher that isn't drawing.

pub mod branding;
pub mod catalog;
pub mod download;
pub mod engine;
pub mod files;
pub mod find;
pub mod github;
pub mod install;
pub mod library;
pub mod log;
pub mod net;
pub mod package;
pub mod settings;
pub mod swap;
pub mod text;
pub mod trouble;
pub mod version;

pub use launcher_platform as platform;

/// The time of day on the player's own clock, such as `14.05`. No colon in any text.
pub fn time_of_day(seconds: i64) -> Option<String> {
    let t = jiff::Timestamp::from_second(seconds).ok()?.to_zoned_datetime(jiff::tz::TimeZone::system());
    Some(format!("{:02}.{:02}", t.hour(), t.minute()))
}
