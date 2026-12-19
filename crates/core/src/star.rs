//! A port asks once for a star on GitHub, when the player has had the time to like it.

use serde::{Deserialize, Serialize};

/// So long it has been played by then, in seconds.
const ENOUGH: i64 = 2 * 3600;
/// After so many sessions without an answer it is left at that.
const PASSES: u8 = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Star {
    /// The port asks now.
    pub asks: bool,
    /// The player has seen it ask since the last session.
    pub seen: bool,
    /// The sessions since then that went by without an answer.
    pub passed: u8,
    /// Answered, or passed over often enough. It never asks again.
    pub over: bool,
}

impl Star {
    /// A session is over, with `played` seconds in all by now. `well` is a game that ended as it should:
    /// nobody is asked right after an error.
    pub fn session(&mut self, played: i64, well: bool) {
        self.passed = self.passed.saturating_add(u8::from(std::mem::take(&mut self.seen)));
        self.over |= self.passed >= PASSES;
        self.asks = !self.over && well && played >= ENOUGH;
    }

    /// The player went to look. Whether there is a star now only GitHub knows.
    pub fn answered(&mut self) {
        *self = Star { over: true, ..Star::default() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_asks_once_and_at_a_good_moment() {
        let mut s = Star::default();
        s.session(ENOUGH - 1, true);
        assert!(!s.asks, "too early");
        s.session(ENOUGH, false);
        assert!(!s.asks, "after an error");
        // Nothing has gone by while nobody saw it, such as for somebody who plays from the library.
        for _ in 0..9 {
            s.session(ENOUGH, true);
            assert!(s.asks);
        }
        for more in [true, true, false, false] {
            s.seen = s.asks;
            s.session(ENOUGH, true);
            assert_eq!(s.asks, more);
        }

        let mut s = Star { asks: true, seen: true, ..Star::default() };
        s.answered();
        s.session(9 * ENOUGH, true);
        assert!(!s.asks);
    }
}
