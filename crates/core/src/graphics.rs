//! Which graphics card draws the window. What draws opens the card's driver right inside the launcher, and a driver
//! that crashes or never answers takes the launcher with it. So each card is tried first, in a program of its own
//! that draws one picture with it and ends. What came of that is kept in `graphics.txt`, a line for each thing that
//! happened, so nothing is tried again before the launcher, the system or the driver is another one.
//!
//! What still goes wrong with the window itself is kept there too, by the launcher or by its last breath
//! (`when_crashed`). The next start reads it and takes another card.

use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant};

use launcher_platform::{Card, Places};

/// What came of trying a card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trial {
    /// It draws what it should.
    Fine,
    /// The program died inside of it.
    Crashed(String),
    /// It can't, or draws something else.
    Refused(String),
    /// It never answered.
    Silent,
    /// Nothing can be tried on this PC. So the card is taken as it is.
    Untried,
}

/// A card that misses so often isn't tried any more. A crash is enough on its own.
const MISSES: usize = 2;
/// Two crashes within this many seconds, with the window there already, are the card's fault, for a day. A card that
/// went away may be the fault of a game that ran, so that takes one more.
const SOON: i64 = 600;
const DAY: i64 = 86_400;
/// After so long whatever was wrong with a card is forgotten, as it may have been something else that week.
const WEEK: i64 = 7 * DAY;
/// So many ends it didn't want within this many seconds, and the launcher stops coming back by itself.
const ENDS: usize = 4;
const LATELY: i64 = 300;

/// What is known of a card.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Known {
    /// How the tries went since the last one that was fine.
    fine: bool,
    crashed: bool,
    misses: usize,
    /// The window's first picture with it was a crash.
    died: bool,
    /// When there was no window with it, though the try had been fine.
    stood: Vec<i64>,
    /// When the launcher broke down with the window already there, and whether it crashed.
    broke: Vec<(i64, bool)>,
    /// What was wrong the last time.
    why: String,
}

impl Known {
    fn usable(&self, now: i64) -> bool {
        let close = |at: Vec<i64>, n: usize| at.windows(n).any(|w| w[n - 1] - w[0] <= SOON && now - w[n - 1] < DAY);
        let often = close(self.broke.iter().filter(|b| b.1).map(|b| b.0).collect(), 2) || close(self.broke.iter().map(|b| b.0).collect(), 3);
        // This can be the PC's fault too, when other programs keep the card busy.
        let stood = self.stood.iter().filter(|at| now - **at < DAY).count();
        // What came to nothing just now would do so again, whoever starts it.
        let just = self.stood.last().is_some_and(|at| now - at < LATELY);
        !(self.crashed || self.died || self.misses >= MISSES || stood >= MISSES || often || just)
    }
}

/// What the lines say, all together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Memory {
    cards: BTreeMap<String, Known>,
    /// When the launcher came to an end it didn't want, whether it crashed, and why.
    ends: Vec<(i64, bool, String)>,
    /// The lines that still mean something.
    kept: Vec<String>,
}

/// The launcher with one card, from when the window is begun.
struct Turn {
    id: String,
    began: i64,
    lines: Vec<String>,
    drawn: bool,
}

impl Memory {
    /// A line is `<what> <when> <more> | <why>`.
    fn read(text: &str, now: i64) -> Memory {
        let mut m = Memory::default();
        let mut turn: Option<Turn> = None;
        for line in text.lines() {
            let (first, why) = line.split_once(" | ").unwrap_or((line, ""));
            let mut words = first.split(' ');
            let mut word = || words.next().unwrap_or_default();
            let (what, at) = (word(), word().parse::<i64>().unwrap_or(0));
            let (id, how) = (word().to_owned(), word());
            if now - at > WEEK && how != "fine" {
                continue;
            }
            match what {
                "tried" => {
                    let known = m.cards.entry(id).or_default();
                    known.fine = how == "fine";
                    match how {
                        "fine" => (known.crashed, known.misses) = (false, 0),
                        "crashed" => known.crashed = true,
                        _ => known.misses += 1,
                    }
                    if !why.is_empty() {
                        known.why = why.to_owned();
                    }
                    m.kept.push(line.to_owned());
                }
                "draws" => {
                    // The one before never said how it ended.
                    m.left(turn.take());
                    turn = Some(Turn { id, began: at, lines: vec![line.to_owned()], drawn: false });
                }
                "drawn" => {
                    if let Some(t) = &mut turn {
                        t.lines.push(line.to_owned());
                        t.drawn = true;
                    }
                }
                "closed" => turn = None,
                "failed" | "broke" | "crashed" => {
                    let crashed = what == "crashed";
                    m.ends.push((at, crashed, why.to_owned()));
                    if let Some(t) = turn.take() {
                        let known = m.cards.entry(t.id).or_default();
                        known.why = why.to_owned();
                        match (t.drawn, crashed) {
                            (true, _) => known.broke.push((at, crashed)),
                            (false, true) => known.died = true,
                            (false, false) => known.stood.push(at),
                        }
                        m.kept.extend(t.lines);
                    }
                    m.kept.push(line.to_owned());
                }
                _ => {}
            }
        }
        m.left(turn);
        m
    }

    /// A turn that says nothing of its end. With the window there it was ended from outside, such as by a power cut.
    /// Without one it came to nothing.
    fn left(&mut self, turn: Option<Turn>) {
        if let Some(t) = turn.filter(|t| !t.drawn) {
            self.kept.extend(t.lines);
            self.kept.push(format!("failed {}", t.began));
            self.ends.push((t.began, false, String::new()));
            self.cards.entry(t.id).or_default().stood.push(t.began);
        }
    }

    fn known(&self, card: &Card) -> Known {
        self.cards.get(&card.id).cloned().unwrap_or_default()
    }

    /// The ends it didn't want just now, each with whether it crashed.
    fn lately(&self, now: i64) -> impl Iterator<Item = bool> {
        self.ends.iter().filter(move |(at, ..)| (0..LATELY).contains(&(now - at))).map(|e| e.1)
    }

    /// Whether the launcher comes to such an end again and again.
    pub fn again_and_again(&self, now: i64) -> bool {
        self.lately(now).count() >= ENDS
    }

    /// Why it did so the last time.
    pub fn last(&self) -> String {
        self.ends.last().map(|e| e.2.clone()).unwrap_or_default()
    }

    /// Whether it is better to leave out what isn't needed for the window. It crashed twice just now, and that may be
    /// something else than the card.
    pub fn careful(&self, now: i64) -> bool {
        self.lately(now).filter(|crashed| *crashed).count() >= 2
    }
}

/// The file with those lines. Each is added in one go, so more than one program can do that.
#[derive(Clone, Debug)]
pub struct Notes(PathBuf);

/// The lines in which a crash says so itself, with `{time}` and `{what}` filled in then.
pub const CRASHED: &str = "crashed {time} | {what}";

impl Notes {
    /// Where they are, for a crash before anything is known.
    pub fn at(places: &Places) -> Notes {
        Notes(places.own_cache.join("graphics.txt"))
    }

    /// Reads what is known. What was found with another launcher, system or whatever `about` names is forgotten.
    pub fn open(places: &Places, about: &str) -> (Notes, Memory) {
        let notes = Notes::at(places);
        let text = std::fs::read_to_string(&notes.0).unwrap_or_default();
        let (first, rest) = text.split_once('\n').unwrap_or((&text, ""));
        let memory = if first == about { Memory::read(rest, crate::now()) } else { Memory::default() };
        let kept: String = std::iter::once(about).chain(memory.kept.iter().map(String::as_str)).map(|l| format!("{l}\n")).collect();
        if kept != text {
            _ = std::fs::create_dir_all(&places.own_cache);
            _ = std::fs::write(&notes.0, kept);
        }
        (notes, memory)
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Adds what happened now.
    fn add(&self, what: &str, more: &str) {
        let line = format!("{what} {} {}", crate::now(), more.replace(['\r', '\n'], " ")).trim_end().to_owned() + "\n";
        let added = std::fs::File::options().append(true).create(true).open(&self.0).and_then(|mut f| f.write_all(line.as_bytes()));
        if let Err(e) = added {
            log::warn!("{} can't be written: {e}", self.0.display());
        }
    }

    fn tried(&self, card: &Card, trial: &Trial) {
        let (how, why) = match trial {
            Trial::Fine => ("fine", String::new()),
            Trial::Crashed(w) => ("crashed", format!(" | {w}")),
            Trial::Refused(w) => ("refused", format!(" | {w}")),
            Trial::Silent => ("silent", String::new()),
            Trial::Untried => return,
        };
        self.add("tried", &format!("{} {how}{why}", card.id));
    }

    /// The window is about to be drawn with this card.
    pub fn draws(&self, card: &Card) {
        self.add("draws", &card.id);
    }

    /// It was drawn.
    pub fn drawn(&self) {
        self.add("drawn", "");
    }

    /// The launcher ends as it should.
    pub fn closed(&self) {
        self.add("closed", "");
    }

    /// There is no window with this card.
    pub fn failed(&self, why: &str) {
        self.add("failed", &format!("| {why}"));
    }

    /// The launcher stopped because the card went away, or at a mistake of its own. A crash says so itself (`CRASHED`).
    pub fn broke(&self, why: &str) {
        self.add("broke", &format!("| {why}"));
    }
}

/// How long a card gets before the next one is tried beside it, how long all of them get, and how long the window.
#[derive(Clone, Copy, Debug)]
pub struct Patience {
    pub each: Duration,
    pub all: Duration,
    pub window: Duration,
}

impl Default for Patience {
    fn default() -> Patience {
        Patience { each: Duration::from_secs(6), all: Duration::from_secs(45), window: Duration::from_secs(12) }
    }
}

enum At {
    Waits,
    /// Since when, and whether it is already known to take long.
    Tries(Instant, bool),
    Fine,
    Out(String),
}

/// The first of these cards that can draw. One that is known to is taken at once, and the others are tried. One that
/// takes long is still waited for beside this, and what comes of it counts for the next start. An error has each
/// card and what is wrong with it. `again`: the launcher came back by itself, so with nothing left it gives up.
pub fn choose(notes: &Notes, memory: &Memory, cards: &[Card], again: bool, patience: Patience, try_it: impl Fn(&Card) -> Trial + Clone + Send + 'static) -> Result<Card, Vec<(String, String)>> {
    let now = crate::now();
    let mut all: Vec<(&Card, At)> = cards.iter().map(|c| (c, memory.known(c))).map(|(c, k)| (c, if !k.usable(now) { At::Out(k.why) } else if k.fine { At::Fine } else { At::Waits })).collect();
    if !again && all.iter().all(|(_, at)| matches!(at, At::Out(_))) {
        // There is nothing to lose. Whatever was wrong may be mended by now.
        all.iter_mut().for_each(|(_, at)| *at = At::Waits);
    }
    let (give, said) = channel();
    let begun = Instant::now();
    loop {
        // The first one that isn't out of it, and those after it where it takes too long.
        let mut wait = None;
        for (i, (card, at)) in all.iter_mut().enumerate() {
            match at {
                At::Out(_) => continue,
                At::Fine => return Ok((*card).clone()),
                At::Waits => {
                    log::debug!("trying {}", card.name);
                    let (give, notes, card, try_it) = (give.clone(), notes.clone(), (*card).clone(), try_it.clone());
                    std::thread::spawn(move || {
                        let since = Instant::now();
                        let trial = try_it(&card);
                        match &trial {
                            Trial::Fine => log::info!("{} can draw the window, seen in {} ms", card.name, since.elapsed().as_millis()),
                            Trial::Untried => {}
                            t => log::warn!("{} can't draw the window: {t:?}, after {} ms", card.name, since.elapsed().as_millis()),
                        }
                        notes.tried(&card, &trial);
                        _ = give.send((i, trial));
                    });
                    *at = At::Tries(Instant::now(), false);
                    wait = Some(patience.each);
                    break;
                }
                At::Tries(since, _) if since.elapsed() < patience.each => {
                    wait = Some(patience.each.saturating_sub(since.elapsed()));
                    break;
                }
                At::Tries(_, slow) => {
                    // That counts as a miss, until it has an answer after all.
                    if !std::mem::replace(slow, true) {
                        log::warn!("{} takes long", card.name);
                        notes.add("tried", &format!("{} slow", card.id));
                    }
                }
            }
        }
        let left = patience.all.saturating_sub(begun.elapsed());
        let trying = all.iter().any(|(_, at)| matches!(at, At::Tries(..)));
        if !trying || left.is_zero() {
            return Err(all.iter().map(|(c, at)| (format!("{} {}", c.name, c.driver), if let At::Out(w) = at { w.clone() } else { String::new() })).collect());
        }
        match said.recv_timeout(wait.unwrap_or(left).min(left)) {
            Ok((i, Trial::Fine | Trial::Untried)) => all[i].1 = At::Fine,
            Ok((i, Trial::Crashed(w) | Trial::Refused(w))) => all[i].1 = At::Out(w),
            Ok((i, Trial::Silent)) => all[i].1 = At::Out(String::new()),
            Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(id: &str) -> Card {
        Card { name: id.to_uppercase(), id: id.into(), driver: "1".into(), luid: 1, software: id == "warp" }
    }

    fn cards() -> [Card; 3] {
        ["intel", "nvidia", "warp"].map(card)
    }

    /// Lines of the file. `#` in one stands for the time so many seconds ago that is named behind it.
    fn lines(short: &[&str]) -> String {
        let now = crate::now();
        let long = |l: &&str| {
            let (l, ago) = l.split_once('#').map_or((*l, 1000), |(l, n)| (l, n.parse().unwrap()));
            let (what, more) = l.split_once(' ').unwrap_or((l, ""));
            format!("{what} {} {more}", now - ago).trim_end().to_owned() + "\n"
        };
        short.iter().map(long).collect()
    }

    /// What is chosen after these lines, where the tries end as told, and which cards were tried for it.
    fn chosen(before: &[&str], again: bool, ends: &'static [(&str, &str)]) -> (Result<String, Vec<String>>, Vec<String>) {
        static NUMBER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let number = NUMBER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let folder = std::env::temp_dir().join(format!("launcher-graphics-{}-{number}", std::process::id()));
        let places = Places::test("X", &folder);
        std::fs::create_dir_all(&places.own_cache).unwrap();
        std::fs::write(places.own_cache.join("graphics.txt"), format!("one\n{}", lines(before))).unwrap();
        let (notes, memory) = Notes::open(&places, "one");
        let patience = Patience { each: Duration::from_millis(80), all: Duration::from_millis(900), window: Duration::ZERO };
        let got = choose(&notes, &memory, &cards(), again, patience, |c| {
            let how = ends.iter().find(|(id, _)| *id == c.id).map_or("fine", |(_, h)| *h);
            let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
            match how {
                "crash" => Trial::Crashed("c0000005 in driver.dll+12".into()),
                "refuse" => Trial::Refused("no".into()),
                "can't" => Trial::Untried,
                "slow" => {
                    wait(200);
                    Trial::Fine
                }
                "never" => {
                    wait(1100);
                    Trial::Silent
                }
                _ => Trial::Fine,
            }
        });
        let after = std::fs::read_to_string(notes.path()).unwrap();
        // Without the times.
        let tried = after.lines().skip(1 + memory.kept.len()).filter_map(|l| l.strip_prefix("tried ")?.split_once(' ')).map(|(_, l)| l.to_owned()).collect();
        _ = std::fs::remove_dir_all(&folder);
        (got.map(|c| c.id).map_err(|w| w.into_iter().map(|(c, w)| format!("{c}: {w}")).collect()), tried)
    }

    fn ok(id: &str) -> Result<String, Vec<String>> {
        Ok(id.into())
    }

    const FINE: [&str; 2] = ["tried intel fine", "tried nvidia fine"];

    fn after_fine(more: &[&'static str]) -> Vec<&'static str> {
        FINE.iter().chain(more).copied().collect()
    }

    #[test]
    fn a_card_is_tried_once_and_then_known() {
        assert_eq!(chosen(&[], false, &[]), (ok("intel"), vec!["intel fine".into()]));
        assert_eq!(chosen(&["tried intel fine"], false, &[("intel", "crash")]), (ok("intel"), vec![]));
        // The owner's laptop: the first card's driver crashes, the second one is fine.
        assert_eq!(chosen(&[], false, &[("intel", "crash")]), (ok("nvidia"), vec!["intel crashed | c0000005 in driver.dll+12".into(), "nvidia fine".into()]));
        assert_eq!(chosen(&["tried intel crashed | x", "tried nvidia fine"], false, &[]), (ok("nvidia"), vec![]));
        assert_eq!(chosen(&[], false, &[("intel", "refuse"), ("nvidia", "crash")]).0, ok("warp"));
        // Where nothing can be tried the first one is taken, and that says nothing about it.
        assert_eq!(chosen(&[], false, &[("intel", "can't")]), (ok("intel"), vec![]));
        // One that said no is asked once more another time, and then no more.
        assert_eq!(chosen(&["tried intel refused | x", "tried nvidia fine"], false, &[]), (ok("intel"), vec!["intel fine".into()]));
        assert_eq!(chosen(&["tried intel refused | x", "tried intel silent", "tried nvidia fine"], false, &[]), (ok("nvidia"), vec![]));
        // After a week it gets another chance. What was fine stays so.
        assert_eq!(chosen(&["tried intel crashed | x#700000", "tried nvidia fine#700000"], false, &[]), (ok("intel"), vec!["intel fine".into()]));
        assert_eq!(chosen(&["tried intel crashed | x#700000", "tried nvidia fine#700000"], false, &[("intel", "crash")]).0, ok("nvidia"));
        // With another launcher or system everything is tried anew, and with another driver the card has another id.
        let folder = std::env::temp_dir().join(format!("launcher-graphics-{}-about", std::process::id()));
        let places = Places::test("X", &folder);
        let (notes, _) = Notes::open(&places, "one");
        notes.tried(&card("intel"), &Trial::Crashed("x".into()));
        let crashed = |about: &str| Notes::open(&places, about).1.known(&card("intel")).crashed;
        assert_eq!((crashed("one"), crashed("two"), crashed("one")), (true, false, false));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn one_that_takes_long_isnt_waited_for() {
        assert_eq!(chosen(&[], false, &[("intel", "never")]), (ok("nvidia"), vec!["intel slow".into(), "nvidia fine".into()]));
        assert_eq!(chosen(&["tried nvidia fine"], false, &[("intel", "never")]).0, ok("nvidia"));
        // Twice so, or never an answer in all that time, and it is left out. One that did answer is taken at once.
        assert_eq!(chosen(&["tried intel slow", "tried nvidia fine", "tried intel slow"], false, &[]), (ok("nvidia"), vec![]));
        assert_eq!(chosen(&["tried intel slow", "tried nvidia fine", "tried intel silent"], false, &[]), (ok("nvidia"), vec![]));
        assert_eq!(chosen(&["tried intel slow", "tried nvidia fine", "tried intel fine"], false, &[]), (ok("intel"), vec![]));
        // The better one is still taken when it comes before the next one is known.
        assert_eq!(chosen(&[], false, &[("intel", "slow"), ("nvidia", "never"), ("warp", "never")]).0, ok("intel"));
        assert_eq!(chosen(&[], false, &[("intel", "never"), ("nvidia", "never"), ("warp", "never")]).0, Err(vec!["INTEL 1: ".into(), "NVIDIA 1: ".into(), "WARP 1: ".into()]));
    }

    #[test]
    fn what_goes_wrong_with_the_window_counts_too() {
        let next = |more: &[&'static str], again| chosen(&after_fine(more), again, &[]).0;
        // It closed as it should, or was ended from outside.
        assert_eq!(next(&["draws intel", "drawn", "closed"], false), ok("intel"));
        assert_eq!(next(&["draws intel", "closed"], false), ok("intel"));
        assert_eq!(next(&["draws intel", "drawn"], false), ok("intel"));
        // A crash at the first picture would only come again.
        assert_eq!(next(&["draws intel", "crashed | x"], true), ok("nvidia"));
        assert_eq!(next(&["draws intel", "crashed | x"], false), ok("nvidia"));
        assert_eq!(next(&["draws intel#700000", "crashed | x#700000"], false), ok("intel"));
        // No window for another reason: another card for now, and this one again after a while. Twice is enough.
        assert_eq!(next(&["draws intel#30", "failed | x#5"], true), ok("nvidia"));
        assert_eq!(next(&["draws intel#30", "failed | x#5"], false), ok("nvidia"));
        assert_eq!(next(&["draws intel", "failed | x"], false), ok("intel"));
        assert_eq!(next(&["draws intel#30", "broke | x#5"], false), ok("nvidia"));
        assert_eq!(next(&["draws intel", "broke | x"], false), ok("intel"));
        assert_eq!(next(&["draws intel", "failed | x", "draws intel", "failed"], false), ok("nvidia"));
        assert_eq!(next(&["draws intel#90000", "failed | x#90000", "draws intel", "failed"], false), ok("intel"));
        // Ended without a word, by the driver or by the player. Whoever tries again at once gets another card.
        assert_eq!(next(&["draws intel#20"], false), ok("nvidia"));
        assert_eq!(next(&["draws intel"], false), ok("intel"));
        assert_eq!(next(&["draws intel", "draws intel"], false), ok("nvidia"));
        // With the window there once can happen. Twice in a row is the card's fault, for a day.
        assert_eq!(next(&["draws intel", "drawn", "crashed | x#5"], true), ok("intel"));
        assert_eq!(next(&["draws intel", "drawn", "crashed | x#65", "draws intel#60", "drawn#59", "crashed | x#5"], true), ok("nvidia"));
        assert_eq!(next(&["draws intel", "drawn", "crashed | x#5000", "draws intel#60", "drawn#59", "crashed | x#5"], true), ok("intel"));
        assert_eq!(next(&["draws intel", "drawn", "crashed | x#90060", "draws intel", "drawn", "crashed | x#90000"], false), ok("intel"));
        // A card that went away may be a game's fault, so that takes three times.
        let gone = ["draws intel#70", "drawn#69", "broke | x#65", "draws intel#60", "drawn#59", "broke | x#5"];
        assert_eq!(next(&gone, true), ok("intel"));
        assert_eq!(next(&[&gone[..], &["draws intel#4", "drawn#3", "broke | x#1"]].concat(), true), ok("nvidia"));
    }

    #[test]
    fn it_gives_up_only_when_it_came_back_by_itself() {
        let none = ["tried intel crashed | a", "tried nvidia crashed | b", "tried warp crashed | c"];
        assert_eq!(chosen(&none, true, &[]), (Err(vec!["INTEL 1: a".into(), "NVIDIA 1: b".into(), "WARP 1: c".into()]), vec![]));
        // Opened by the player it tries everything once more, and what works then stays.
        assert_eq!(chosen(&none, false, &[("intel", "crash")]).0, ok("nvidia"));
        let now = crate::now();
        let crashes = |n: usize| Memory::read(&lines(&["draws intel#40", "drawn#39", "crashed | here#38"]).repeat(n), now);
        assert_eq!((crashes(1).careful(now), crashes(2).careful(now), crashes(3).again_and_again(now), crashes(4).again_and_again(now)), (false, true, false, true));
        let gone = Memory::read(&lines(&["draws intel#40", "drawn#39", "broke | gone#38"]).repeat(4), now);
        assert_eq!((gone.careful(now), gone.again_and_again(now)), (false, true));
        assert_eq!((crashes(4).again_and_again(now + 1000), crashes(4).last()), (false, "here".into()));
    }

    #[test]
    fn only_what_still_matters_is_kept() {
        let now = crate::now();
        let done = ["draws intel", "drawn", "closed"];
        let bad = ["draws intel", "drawn", "crashed | x"];
        let all: Vec<&str> = ["tried intel fine"].iter().chain(&done).chain(&bad).chain(&done).copied().collect();
        let left: Vec<&str> = ["tried intel fine"].iter().chain(&bad).copied().collect();
        assert_eq!(Memory::read(&lines(&all), now).kept.join("\n") + "\n", lines(&left));
        // Read again it says the same.
        let once = Memory::read(&lines(&["tried intel slow", "draws intel", "draws nvidia", "crashed | y"]), now);
        assert_eq!(Memory::read(&once.kept.join("\n"), now), once);
        assert!(!once.known(&card("nvidia")).usable(now) && once.known(&card("intel")).usable(now + 1000));
    }
}
