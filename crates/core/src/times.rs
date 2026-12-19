//! How long each game was played, for games started from the launcher.

use std::collections::BTreeMap;
use std::path::PathBuf;

use launcher_platform::Places;
use serde::{Deserialize, Serialize};

use crate::star::Star;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// When it began, in seconds since 1970.
    pub start: i64,
    pub seconds: i64,
}

impl Session {
    pub fn end(&self) -> i64 {
        self.start + self.seconds
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Times {
    /// Every session of each port, the oldest first.
    pub games: BTreeMap<String, Vec<Session>>,
    /// Sessions going on, written down once a minute, so one isn't lost when the launcher goes first.
    pub running: BTreeMap<String, Session>,
    /// What came of asking for a star on GitHub, which goes by the time played.
    pub stars: BTreeMap<String, Star>,
}

pub fn path(places: &Places) -> PathBuf {
    places.own_config.join("play-time.toml")
}

impl Times {
    pub fn load(places: &Places) -> Times {
        crate::files::read_own(&path(places))
    }

    pub fn save(&self, places: &Places) {
        _ = crate::files::write_own(&path(places), self);
    }

    pub fn sessions(&self, id: &str) -> &[Session] {
        self.games.get(id).map_or(&[], Vec::as_slice)
    }

    /// All of them together, in seconds.
    pub fn total(&self, id: &str) -> i64 {
        self.sessions(id).iter().map(|s| s.seconds).sum()
    }

    /// When the game was last played.
    pub fn last(&self, id: &str) -> Option<i64> {
        self.sessions(id).iter().map(Session::end).max()
    }

    /// How far the session going on is now.
    pub fn going(&mut self, id: &str, start: i64, now: i64) {
        // A clock that was set back must not make a session shorter than nothing.
        self.running.insert(id.to_owned(), Session { start, seconds: (now - start).max(0) });
    }

    /// The session going on is over, as long as it was last seen.
    pub fn ended(&mut self, id: &str) {
        if let Some(s) = self.running.remove(id) {
            self.games.entry(id.to_owned()).or_default().push(s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sessions_add_up() {
        let mut t = Times::default();
        assert_eq!((t.total("a"), t.last("a")), (0, None));
        t.going("a", 1000, 1000);
        t.going("a", 1000, 4600);
        assert_eq!(t.total("a"), 0);
        t.ended("a");
        t.ended("a");
        t.going("a", 9000, 8000);
        t.ended("a");
        assert_eq!((t.total("a"), t.last("a"), t.sessions("a").len()), (3600, Some(9000), 2));
        t.going("b", 1, 2);
        t.stars.insert("a".to_owned(), Star { asks: true, ..Star::default() });
        assert_eq!(toml::from_str::<Times>(&toml::to_string_pretty(&t).unwrap()).unwrap(), t);
    }
}
