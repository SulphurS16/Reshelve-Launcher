//! What the player's Discord shows: the launcher, or the game that was started from it. It is told to the
//! Discord program on this PC through its own local line, and nothing goes anywhere else. Without that program
//! nothing happens at all.

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::time::{Duration, Instant};

use launcher_platform::Line;
use serde_json::{Value, json};

use crate::branding::NAME;

/// What is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Showing {
    /// The game's name, which stands in the player's status line. None for the launcher itself.
    pub game: Option<String>,
    /// A line under it.
    pub more: String,
    /// The name of the large picture, one of those the launcher's Discord app has. A game's has the launcher's own
    /// small in its corner.
    pub picture: String,
    /// Since when, in seconds since 1970.
    pub since: Option<i64>,
}

/// The line to Discord. Dropped, nothing is shown any more.
pub struct Discord(Sender<Option<Showing>>);

/// How often it is looked whether Discord has been started meanwhile.
const AGAIN: Duration = Duration::from_secs(20);
/// How often it is listened, while there is a line.
const LISTEN: Duration = Duration::from_secs(2);

/// The name of the launcher's icon among those pictures.
pub const ICON: &str = "launcher";

const HELLO: u32 = 0;
const FRAME: u32 = 1;
const CLOSE: u32 = 2;
const PING: u32 = 3;
const PONG: u32 = 4;

impl Discord {
    /// `app` is the number of the launcher's Discord app, `name` what Discord's line is called but for the digit
    /// at its end.
    pub fn start(app: &str, name: &str) -> Discord {
        let (tell, told) = channel();
        let (app, name) = (app.to_owned(), name.to_owned());
        std::thread::spawn(move || work(&app, &name, &told));
        Discord(tell)
    }

    pub fn show(&self, what: Option<Showing>) {
        _ = self.0.send(what);
    }
}

fn work(app: &str, name: &str, told: &Receiver<Option<Showing>>) {
    let (mut wanted, mut shown, mut line) = (None, None, None::<Line>);
    let mut tried: Option<Instant> = None;
    let mut count = 0u32;
    loop {
        match told.recv_timeout(if line.is_some() { LISTEN } else { AGAIN }) {
            Ok(w) => wanted = told.try_iter().last().unwrap_or(w),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if wanted.is_none() {
            // Closing the line takes away what was shown.
            line = None;
            shown = None;
            continue;
        }
        if line.is_none() && tried.is_none_or(|t| t.elapsed() >= AGAIN || shown.is_none() && t.elapsed() > LISTEN) {
            tried = Some(Instant::now());
            line = (0..10).find_map(|n| greet(app, &format!("{name}{n}")));
            shown = None;
        }
        let Some(l) = &mut line else { continue };
        let done = listen(l).and_then(|()| {
            if shown == wanted {
                return Some(());
            }
            count += 1;
            send(l, FRAME, &frame(wanted.as_ref(), count))?;
            shown.clone_from(&wanted);
            Some(())
        });
        if done.is_none() {
            log::info!("Discord is gone");
            line = None;
        }
    }
}

/// Opens a line and says who is there. Discord answers when it knows the app.
fn greet(app: &str, name: &str) -> Option<Line> {
    let mut l = Line::open(name).ok()?;
    send(&mut l, HELLO, &json!({ "v": 1, "client_id": app }))?;
    let since = Instant::now();
    while since.elapsed() < Duration::from_secs(4) {
        if let Some((what, _)) = take(&mut l)? {
            log::info!("Discord {}", if what == FRAME { "is there" } else { "doesn't take the launcher" });
            return (what == FRAME).then_some(l);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    None
}

/// Answers what Discord asks. None once the line is broken.
fn listen(l: &mut Line) -> Option<()> {
    while let Some((what, words)) = take(l)? {
        match what {
            PING => send(l, PONG, &words)?,
            CLOSE => return None,
            _ => {}
        }
    }
    Some(())
}

/// The next thing Discord has said, if there is one. None once the line is broken.
fn take(l: &mut Line) -> Option<Option<(u32, Value)>> {
    if l.waiting().ok()? < 8 {
        return Some(None);
    }
    let head = l.take(8).ok()?;
    let number = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    let long = number(4) as usize;
    if long > 1 << 20 {
        return None;
    }
    let words = l.take(long).ok()?;
    Some(Some((number(0), serde_json::from_slice(&words).unwrap_or(Value::Null))))
}

fn send(l: &mut Line, what: u32, words: &Value) -> Option<()> {
    let words = words.to_string();
    let bytes = [&what.to_le_bytes()[..], &(words.len() as u32).to_le_bytes(), words.as_bytes()].concat();
    l.send(&bytes).ok()
}

fn frame(what: Option<&Showing>, count: u32) -> Value {
    let activity = what.map(|s| {
        // The status line shows the game's name instead of the launcher's.
        const BY_DETAILS: u8 = 2;
        let mut a = json!({ "state": s.more, "assets": { "large_image": s.picture, "large_text": s.game.as_deref().unwrap_or(NAME) } });
        if let Some(g) = &s.game {
            a["details"] = json!(g);
            a["status_display_type"] = json!(BY_DETAILS);
            a["assets"]["small_image"] = json!(ICON);
            a["assets"]["small_text"] = json!(NAME);
        }
        if let Some(t) = s.since {
            a["timestamps"] = json!({ "start": t });
        }
        a
    });
    json!({ "cmd": "SET_ACTIVITY", "args": { "pid": std::process::id(), "activity": activity }, "nonce": count.to_string() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_games_name_is_what_stands_in_the_status() {
        let s = Showing { game: Some("Demon's Souls".into()), more: "Regaliant 0.3.0".into(), picture: "regaliant".into(), since: Some(5) };
        let f = frame(Some(&s), 1);
        let a = &f["args"]["activity"];
        assert_eq!((a["details"].as_str(), a["state"].as_str(), a["status_display_type"].as_i64(), a["timestamps"]["start"].as_i64()), (Some("Demon's Souls"), Some("Regaliant 0.3.0"), Some(2), Some(5)));
        // Its screenshot is the large picture, and the launcher's icon is in the corner.
        assert_eq!(a["assets"], json!({ "large_image": "regaliant", "large_text": "Demon's Souls", "small_image": "launcher", "small_text": "Reshelve Launcher" }));
        let own = frame(Some(&Showing { game: None, more: "Library".into(), picture: ICON.into(), since: None }), 2);
        assert!(own["args"]["activity"].get("details").is_none() && own["args"]["activity"].get("timestamps").is_none());
        assert_eq!(own["args"]["activity"]["assets"], json!({ "large_image": "launcher", "large_text": "Reshelve Launcher" }));
        assert!(frame(None, 3)["args"]["activity"].is_null());
    }
}
