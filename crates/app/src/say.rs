//! Numbers and troubles in the player's words.

use launcher_core::catalog::Port;
use launcher_core::text::{tr, tr_with};
use launcher_core::trouble::Trouble;

pub fn size(bytes: u64) -> String {
    let mb = bytes as f64 / f64::from(1 << 20);
    if mb >= 1000.0 {
        let gb = mb / 1024.0;
        tr_with("gigabytes", &[("n", &if gb >= 100.0 { format!("{gb:.0}") } else { format!("{gb:.1}") })])
    } else {
        tr_with("megabytes", &[("n", &format!("{:.0}", mb.max(1.0)))])
    }
}

pub fn trouble(t: &Trouble, port: &Port) -> String {
    match t {
        Trouble::Offline => tr("trouble-offline"),
        Trouble::Busy(None) => tr("trouble-busy"),
        Trouble::Busy(Some(until)) => match clock(*until) {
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
        Trouble::Cancelled => String::new(),
    }
}

/// A time of day, as the player's clock shows it.
fn clock(seconds: i64) -> Option<String> {
    launcher_core::time_of_day(seconds)
}
