//! Questions to a port's own program. It knows best whether it can use a copy of the game, what this PC
//! can do and whether the shaders are made, so the launcher asks instead of guessing.

use std::io::{BufRead as _, BufReader, Read as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use launcher_platform::Places;

use crate::catalog::{Asks, Port, Shaders};
use crate::install::{self, Where};
use crate::notes;
use crate::pc_settings::Pc;

/// A port's program, ready to be asked.
pub struct Program<'a> {
    pub port: &'a Port,
    /// The port's folder and where it keeps its things.
    pub folder: &'a Path,
    pub at: &'a Where,
    pub places: &'a Places,
    pub quiet: bool,
}

/// How a program ended, and what it said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    /// None: it was ended, or didn't start.
    pub code: Option<u32>,
    pub lines: Vec<String>,
}

impl Answer {
    pub fn fine(&self) -> bool {
        self.code == Some(0)
    }
}

/// What came of making the shaders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Made {
    All,
    /// It can't make some of them. The game makes those while it runs.
    Nearly,
    /// It was stopped. What was made by then is kept.
    Stopped,
    /// It ended with this code, which says why it can't be done.
    Cannot(u32),
}

/// A program that crashes over one shader is started again and leaves that one out, so many times.
const TRIES: u32 = 8;
/// How long it may take to stop. The graphics driver finishes what it is at.
const PATIENCE: Duration = Duration::from_secs(6);
/// How long it may take to pick its settings. It measures the graphics card for that.
const PATIENCE_TO_PICK: Duration = Duration::from_secs(40);
/// How long an answer that needs the graphics card may take. A driver that never answers mustn't hold everything up.
const PATIENCE_WITH_CARD: Duration = Duration::from_secs(60);

/// What a graphics card is called, out of a port's line about the PC.
fn card(about: &str) -> String {
    about.split(" (").next().unwrap_or_default().trim().to_owned()
}

impl Program<'_> {
    fn asks(&self) -> Option<&Asks> {
        self.port.asks()
    }

    fn command(&self, args: &[String], fill: &[(&str, &Path)]) -> Option<Command> {
        let mut c = Command::new(self.folder.join(&self.port.here()?.program));
        c.current_dir(self.folder);
        for a in args {
            let whole = fill.iter().find(|(k, _)| a == k);
            match whole {
                Some((_, p)) => c.arg(p),
                None => c.arg(a),
            };
        }
        c.envs(self.places.for_started_programs()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        if self.quiet {
            c.envs(self.port.starts().into_iter().flat_map(|s| &s.quiet));
        }
        launcher_platform::unseen(&mut c, false);
        Some(c)
    }

    /// Asks something and waits for the end of it. `cancel` ends the program.
    fn ask(&self, args: &[String], fill: &[(&str, &Path)], cancel: &AtomicBool) -> Answer {
        self.ask_within(args, fill, cancel, None)
    }

    fn ask_within(&self, args: &[String], fill: &[(&str, &Path)], cancel: &AtomicBool, longest: Option<Duration>) -> Answer {
        let nothing = Answer { code: None, lines: Vec::new() };
        let Some(mut c) = self.command(args, fill) else { return nothing };
        let mut child = match c.stdout(Stdio::piped()).spawn() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("{} can't be asked {args:?}: {e}", self.port.port);
                return nothing;
            }
        };
        // Read beside, so a program that says a lot is never held up.
        let said = child.stdout.take().map(|mut o| {
            std::thread::spawn(move || {
                let mut b = Vec::new();
                _ = o.read_to_end(&mut b);
                String::from_utf8_lossy(&b).lines().map(|l| l.trim_end().to_owned()).collect::<Vec<_>>()
            })
        });
        let since = Instant::now();
        let code = loop {
            match child.try_wait() {
                Ok(Some(s)) => break s.code().map(|c| c as u32),
                Ok(None) if cancel.load(Ordering::Relaxed) || longest.is_some_and(|l| since.elapsed() > l) => {
                    self.end(&mut child);
                    break None;
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(20)),
                Err(_) => break None,
            }
        };
        Answer { code, lines: said.and_then(|s| s.join().ok()).unwrap_or_default() }
    }

    /// Asks something for which the program opens the graphics card. One that ends without a word then did so
    /// inside the driver, most likely at the start of what DLSS runs on. It goes around that from the next time
    /// on, so it is asked once more.
    fn ask_card(&self, args: &[String]) -> Answer {
        let known = |c: u32| c < 100 || self.shaders().is_some_and(|s| s.gives_up.contains(&c));
        let never = AtomicBool::new(false);
        let first = self.ask_within(args, &[], &never, Some(PATIENCE_WITH_CARD));
        if first.code.is_none_or(known) {
            return first;
        }
        log::warn!("{} ended with {:?} when it was asked {args:?}", self.port.port, first.code);
        self.ask_within(args, &[], &never, Some(PATIENCE_WITH_CARD))
    }

    /// Closes a program's input, which asks it to end, and ends it by force when it takes too long.
    fn end(&self, child: &mut Child) {
        drop(child.stdin.take());
        let since = Instant::now();
        while matches!(child.try_wait(), Ok(None)) && since.elapsed() < PATIENCE {
            std::thread::sleep(Duration::from_millis(20));
        }
        if matches!(child.try_wait(), Ok(None)) {
            log::warn!("a program didn't end by itself and is ended");
            _ = child.kill();
            _ = child.wait();
            notes::ended_by_somebody(self.port, self.at);
        }
    }

    /// Whether a folder holds a copy of the game the port can use, and what is wrong with it otherwise. None:
    /// the port's program doesn't answer that. `whole`: every byte is read.
    pub fn check(&self, game: &Path, whole: bool, cancel: &AtomicBool) -> Option<Answer> {
        let asks = self.asks().filter(|a| !a.check.is_empty())?;
        let mut args = asks.check.clone();
        args.extend(asks.whole.clone().filter(|_| whole));
        Some(self.ask(&args, &[("{game}", game)], cancel))
    }

    /// The same for the folders the port's own settings name.
    pub fn check_own(&self, whole: bool, cancel: &AtomicBool) -> Option<Answer> {
        let asks = self.asks().filter(|a| !a.check.is_empty())?;
        let args: Vec<String> = asks.check.iter().filter(|a| *a != "{game}").chain(asks.whole.iter().filter(|_| whole)).cloned().collect();
        Some(self.ask(&args, &[], cancel))
    }

    fn pc_file(&self) -> Option<PathBuf> {
        Some(self.at.cache.join(self.asks()?.pc_file.as_ref()?))
    }

    /// What is known of this PC. It is asked again when the program is newer than its last answer.
    pub fn pc(&self) -> Pc {
        let Some((file, asks)) = self.pc_file().zip(self.asks()) else {
            let folder = self.folder;
            return Pc::guess(&launcher_platform::graphics_cards(), |f| folder.join(f).is_file());
        };
        let when = |p: &Path| p.metadata().and_then(|m| m.modified()).ok();
        let program = self.port.here().map(|r| self.folder.join(&r.program)).unwrap_or_default();
        let word = asks.suits.as_ref().and_then(|s| s.word.as_deref());
        if when(&file) < when(&program) {
            let a = self.ask_card(&asks.pc);
            log::info!("{} looked at this PC and ended with {:?}", self.port.port, a.code);
            // Some say it and leave the file to the game.
            if a.lines.iter().any(|l| l.starts_with("fsr ")) {
                return Pc::read(&a.lines.join("\n"), word);
            }
        }
        Pc::read(&std::fs::read_to_string(&file).unwrap_or_default(), word)
    }

    /// The settings that suit this PC, and what its graphics card is called.
    pub fn suits(&self, pc: &Pc) -> Option<(Vec<(String, String)>, String)> {
        let s = self.asks()?.suits.as_ref().filter(|s| !s.by_start && s.writes.is_empty())?;
        let with = s.with.iter().map(|(k, v)| (k.clone(), v.clone()));
        if s.word.is_some() {
            return (!pc.first.is_empty()).then(|| (pc.first.iter().cloned().chain(with).collect(), pc.cards.first().cloned().unwrap_or_default()));
        }
        let a = self.ask_within(&s.args, &[], &AtomicBool::new(false), Some(PATIENCE_WITH_CARD));
        let about = a.lines.first().filter(|_| a.fine())?;
        let set = a.lines[1..].iter().filter_map(|l| l.split_once(" = ")).map(|(k, v)| (k.trim().to_owned(), v.trim().to_owned())).chain(with).collect();
        Some((set, card(about)))
    }

    /// Whether it may have words to write them itself.
    pub fn writes_itself(&self) -> bool {
        self.asks().and_then(|a| a.suits.as_ref()).is_some_and(|s| !s.writes.is_empty())
    }

    /// Has it write the settings that suit this PC into its settings' `file`, which nothing of a game is started
    /// for. What the graphics card is called, once they are there.
    pub fn write_suiting(&self, file: &Path) -> Option<String> {
        let words = &self.asks()?.suits.as_ref()?.writes;
        let a = self.ask_card(words);
        log::info!("{} was asked for its first settings and ended with {:?}", self.port.port, a.code);
        (a.fine() && file.is_file()).then(|| a.lines.first().map(|l| card(l)).unwrap_or_default())
    }

    /// Whether the settings that suit this PC are only picked as the game starts.
    pub fn picks_by_start(&self) -> bool {
        self.asks().and_then(|a| a.suits.as_ref()).is_some_and(|s| s.by_start)
    }

    /// Has them picked by a start that is ended as soon as they are in the settings' `file`. Nothing of it is
    /// seen but a window behind all others for a moment. Whether they are there.
    pub fn pick_by_start(&self, file: &Path) -> bool {
        let start = self.port.starts().cloned().unwrap_or_default();
        let args: Vec<String> = start.args.iter().chain(&start.unprepared).cloned().collect();
        let Some(mut c) = self.command(&args, &[]) else { return false };
        let sessions = || self.at.logs.as_ref().map(|l| install::sessions(l)).unwrap_or_default();
        let before = sessions();
        let mut child = match c.envs(&start.quiet).args(&start.quiet_args).spawn() {
            Ok(c) => c,
            Err(e) => {
                log::warn!("{} can't be started to pick its settings: {e}", self.port.port);
                return false;
            }
        };
        let since = Instant::now();
        let long = || file.metadata().map_or(0, |m| m.len());
        let mut last = 0;
        let there = loop {
            std::thread::sleep(Duration::from_millis(40));
            // Written to its end once it grows no more.
            let now = long();
            if now > 0 && now == last {
                break true;
            }
            last = now;
            if !matches!(child.try_wait(), Ok(None)) || since.elapsed() > PATIENCE_TO_PICK {
                break long() > 0;
            }
        };
        log::info!("{} picked its settings: {there}, after {} ms", self.port.port, since.elapsed().as_millis());
        _ = child.kill();
        _ = child.wait();
        notes::ended_by_somebody(self.port, self.at);
        for l in self.asks().and_then(|a| a.suits.as_ref()).iter().flat_map(|s| &s.leaves) {
            _ = std::fs::remove_file(l.replace("{cache}", &self.at.cache.to_string_lossy()));
        }
        // Its log would pass for the one of the last game.
        for own in sessions().difference(&before).filter(|_| there) {
            _ = crate::swap::remove_folder(own);
        }
        there
    }

    fn shaders(&self) -> Option<&Shaders> {
        self.asks()?.shaders.as_ref()
    }

    /// Whether the game's shaders are all made for this graphics card. Nothing is made by asking. None: there
    /// is nothing to make, or it can't be said.
    pub fn is_made(&self) -> Option<bool> {
        let s = self.shaders()?;
        let a = self.ask_card(&s.made);
        if !a.fine() {
            log::info!("{} can't say whether its shaders are made: {:?}", self.port.port, a.code);
            return None;
        }
        Some(a.lines.iter().any(|l| l.split_whitespace().eq(s.says.split_whitespace())))
    }

    /// Makes them. `far` hears how much is done, from 0 to 1.
    pub fn make(&self, cancel: &AtomicBool, far: &dyn Fn(f32)) -> Made {
        let Some(s) = self.shaders() else { return Made::All };
        launcher_platform::keep_awake(true);
        let mut made = Made::Nearly;
        for turn in 0..TRIES {
            made = match self.make_once(s, cancel, far) {
                _ if cancel.load(Ordering::Relaxed) => Made::Stopped,
                (true, _) | (_, Some(0)) => Made::All,
                (_, Some(c)) if s.gives_up.contains(&c) => Made::Cannot(c),
                (_, code) => {
                    log::warn!("making the shaders ended with {code:?}, turn {turn}");
                    Made::Nearly
                }
            };
            if made != Made::Nearly {
                break;
            }
        }
        launcher_platform::keep_awake(false);
        made
    }

    /// One start of it. Whether it said that all is made, and its code.
    fn make_once(&self, s: &Shaders, cancel: &AtomicBool, far: &dyn Fn(f32)) -> (bool, Option<u32>) {
        let progress = s.progress.as_ref().map(|p| self.at.cache.join(p));
        let stop = progress.as_ref().map(|p| p.with_extension("stop"));
        let clean = || progress.iter().chain(&stop).for_each(|p| _ = std::fs::remove_file(p));
        clean();
        if progress.is_some() {
            _ = std::fs::create_dir_all(&self.at.cache);
        }
        let none = PathBuf::new();
        let Some(mut c) = self.command(&s.make, &[("{progress}", progress.as_deref().unwrap_or(&none))]) else { return (false, None) };
        c.envs(&s.env).stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut child = match c.spawn() {
            Ok(c) => c,
            Err(e) => {
                log::error!("the shaders can't be made: {e}");
                return (false, None);
            }
        };
        let (give, said) = std::sync::mpsc::channel::<String>();
        if let Some(o) = child.stdout.take() {
            std::thread::spawn(move || {
                for l in BufReader::new(o).lines().map_while(Result::ok) {
                    if give.send(l).is_err() {
                        break;
                    }
                }
            });
        }
        let (mut ready, mut last) = (false, String::new());
        let mut hear = |line: &str| {
            if line.trim() == "ready" {
                ready = true;
            } else if let Some(f) = part(line).filter(|_| *line != *last) {
                last = line.to_owned();
                far(f);
            }
        };
        let code = loop {
            while let Ok(l) = said.try_recv() {
                hear(&l);
            }
            if let Some(l) = progress.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| t.lines().next().map(str::to_owned)) {
                hear(&l);
            }
            match child.try_wait() {
                Ok(Some(s)) => break s.code().map(|c| c as u32),
                Err(_) => break None,
                Ok(None) => {}
            }
            if cancel.load(Ordering::Relaxed) {
                if let Some(s) = &stop {
                    _ = std::fs::write(s, "stop\n");
                }
                self.end(&mut child);
                break None;
            }
            std::thread::sleep(Duration::from_millis(60));
        };
        while let Ok(l) = said.recv_timeout(Duration::from_millis(100)) {
            hear(&l);
        }
        clean();
        (ready, code)
    }
}

/// How far `<done> <of>` is.
fn part(line: &str) -> Option<f32> {
    let mut w = line.split_whitespace().map(str::parse::<f64>);
    match (w.next(), w.next(), w.next()) {
        (Some(Ok(n)), Some(Ok(of)), None) if of > 0.0 => Some((n / of).clamp(0.0, 1.0) as f32),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_far_it_is_is_understood() {
        assert_eq!((part("5 10"), part("0 0"), part("ready"), part("1 2 3"), part("12 10")), (Some(0.5), None, None, None, Some(1.0)));
    }
}
