//! The launcher's log. It holds no personal data: the player's folder, user name and PC name are
//! replaced before a line is written. One file per start, the one before kept beside it.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Instant;

use launcher_platform::Places;

struct Logger {
    file: Mutex<std::fs::File>,
    start: Instant,
    hide: Hide,
}

/// What is replaced in every line.
pub struct Hide(Vec<(String, &'static str)>);

impl Hide {
    pub fn new(home: &Path, user: &str, computer: &str) -> Hide {
        let home = home.to_string_lossy().into_owned();
        let mut all = vec![(home.replace('\\', "\\\\"), "%USERPROFILE%"), (home.replace('\\', "/"), "%USERPROFILE%"), (home, "%USERPROFILE%")];
        // A very short name would turn ordinary words into noise and hides nothing worth hiding.
        all.extend([(computer, "<computer>"), (user, "<user>")].into_iter().filter(|(n, _)| n.len() > 2).map(|(n, r)| (n.to_owned(), r)));
        all.retain(|(what, _)| what.len() > 2);
        Hide(all)
    }

    pub fn apply(&self, line: &str) -> String {
        self.0.iter().fold(line.to_owned(), |text, (what, with)| replace_any_case(&text, what, with))
    }
}

/// Replaces whole words only: a user called Sam is hidden, the word Same stays.
fn replace_any_case(text: &str, what: &str, with: &str) -> String {
    let (low, find) = (text.to_ascii_lowercase(), what.to_ascii_lowercase());
    let (mut out, mut at) = (String::with_capacity(text.len()), 0);
    while let Some(i) = low[at..].find(&find) {
        let (start, end) = (at + i, at + i + find.len());
        let inside = text[..start].chars().next_back().is_some_and(char::is_alphanumeric) || text[end..].chars().next().is_some_and(char::is_alphanumeric);
        out.push_str(&text[at..start]);
        out.push_str(if inside { &text[start..end] } else { with });
        at = end;
    }
    out.push_str(&text[at..]);
    out
}

impl log::Log for Logger {
    fn enabled(&self, m: &log::Metadata) -> bool {
        // The drawing and network libraries only speak up when something is wrong.
        m.level() <= if m.target().starts_with("launcher") { log::Level::Debug } else if m.target().contains("::vulkan") { log::Level::Error } else { log::Level::Warn }
    }

    fn log(&self, r: &log::Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let letter = &r.level().as_str()[..1];
        let from = if r.target().starts_with("launcher") { String::new() } else { format!("{} ", r.target()) };
        let line = self.hide.apply(&format!("[{:>8.3}] {letter} {from}{}", self.start.elapsed().as_secs_f64(), r.args()));
        if let Ok(mut f) = self.file.lock() {
            _ = writeln!(f, "{line}");
        }
    }

    fn flush(&self) {}
}

pub fn path(places: &Places) -> PathBuf {
    places.own_cache.join("launcher.log")
}

/// Starts the log. Without one the launcher still runs. `goes_on`: it came back after something went wrong, and the
/// same file tells all of it.
pub fn start(places: &Places, goes_on: bool) {
    let path = path(places);
    _ = std::fs::create_dir_all(&places.own_cache);
    if !goes_on {
        _ = std::fs::rename(&path, path.with_file_name("launcher.old.log"));
    }
    let Ok(file) = std::fs::File::options().create(true).append(true).open(&path) else { return };
    let hide = Hide::new(&launcher_platform::known_folders().home, &launcher_platform::user_name(), &launcher_platform::computer_name());
    if log::set_boxed_logger(Box::new(Logger { file: Mutex::new(file), start: Instant::now(), hide })).is_ok() {
        log::set_max_level(log::LevelFilter::Debug);
    }
    log::info!("{} {} on {}", crate::branding::NAME, crate::branding::version(), launcher_platform::SYSTEM);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_personal_is_left_in_a_line() {
        let h = Hide::new(Path::new(r"C:\Users\Alex Doe"), "Alex Doe", "ALEX-PC");
        let line = h.apply(r#"opened "C:\\Users\\Alex Doe\\Games" and c:\users\alex doe\x and C:/Users/Alex Doe/y on alex-pc for alex doe"#);
        assert_eq!(line, r#"opened "%USERPROFILE%\\Games" and %USERPROFILE%\x and %USERPROFILE%/y on <computer> for <user>"#);
        assert_eq!(Hide::new(Path::new(r"C:\Users\Al"), "Al", "").apply("Also all"), "Also all");
        let h = Hide::new(Path::new(r"C:\Users\sam"), "sam", "");
        assert_eq!(h.apply(r"Same, SamPort/Samson, C:\Users\samuel, C:\Users\sam\x, sam-1, Sam"), r"Same, SamPort/Samson, C:\Users\samuel, %USERPROFILE%\x, <user>-1, <user>");
    }
}
