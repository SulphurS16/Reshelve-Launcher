//! Scripted runs: the real launcher, clicked through as a player would, from a file of simple lines.
//!
//! The steps go in as mouse moves, clicks and key presses where the window library hands them over, so
//! everything after that is the launcher as it is. Controls are found by the names screen readers
//! get. The real mouse and keyboard are kept out while a run goes on, and the run never touches
//! them: the owner can use the PC meanwhile.
//!
//! ```text
//! size 1200 780            the window's size
//! scale 1.5                everything so much larger, as on a screen with Windows' scaling
//! wait "Install" 20        until something with that name is there (10 seconds if none are given)
//! gone "Installing"        until nothing has that name
//! click "Settings" 2       with the mouse, the second one of that name from the top
//! turns "Settings"         clicks it, and every frame from then on has the old page whole or the new one whole,
//!                          never anything between the two
//! hover "Install"
//! key Tab                  a key, by egui's names
//! pad South                a button of a controller only this run has. More of them one after the other
//! type "some text"
//! scroll -300              the wheel, over the middle of the window
//! expect "Light"           there right now
//! never "Error"            not there right now
//! chosen "Light"           there, and on or chosen
//! marked "Light"           there, and where the keyboard and the controller are
//! shot library             a picture, shots/NN-library.png, once everything has come to rest
//! glance fading            a picture right now
//! sleep 500                milliseconds
//! idle 3000                as long without touching anything, and nothing may be drawn meanwhile
//! answer "home/Games"      what the folder window answers the next time, in the test folder
//! file "home/a.txt" "x"    the file is there (and holds x), in the test folder. A folder called *
//!                          is the one changed last, such as a game's newest log. 2 seconds, or more
//! no-file "home/a.txt"     nothing is there
//! append "home/a.txt" "x"  adds a line to a file
//! remove "home/a"          takes a file or a folder away, in the test folder
//! closes 30                the launcher closes by itself within so many seconds
//! close-game               asks the running games to close, as their windows' close buttons do
//! crash                    the launcher crashes, as inside a broken driver. `panics`: at a mistake of its own
//! lose-card                the graphics card is taken from the launcher, as when it gets a new driver
//! start "home/a.exe"        starts a program there, as if the player had started it elsewhere
//! open-again "--play x"    starts the launcher once more on the same folder, which has to go by itself. With
//!                          more words for it, as a shortcut has
//! tell "release 1.1"       something for the stand-in for GitHub to do
//! ```

use std::collections::{HashSet, VecDeque};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use launcher_pad::Button;
use egui::accesskit::{Node, NodeId, Role, Toggled};
use egui::{Context, Event, FullOutput, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, RawInput, Rect, TouchPhase, ViewportCommand, pos2, vec2};

/// How the run ended, for the program's exit code.
pub static RESULT: AtomicI32 = AtomicI32::new(0);
/// Set when a script wants the running games closed.
pub static CLOSE_GAME: AtomicBool = AtomicBool::new(false);

/// The graphics card, for a script that takes it away.
pub static DEVICE: Mutex<Option<eframe::wgpu::Device>> = Mutex::new(None);
/// Buttons a script wants pressed on its controller, and what came of them.
pub static PRESSES: Mutex<Vec<Button>> = Mutex::new(Vec::new());
pub static BY_PAD: Mutex<Vec<Event>> = Mutex::new(Vec::new());

fn button(name: &str) -> Option<Button> {
    use Button::*;
    [Up, Down, Left, Right, South, East, West, North, LeftShoulder, RightShoulder, LeftTrigger, RightTrigger, Start, Back].into_iter().find(|b| format!("{b:?}") == name)
}

struct Step {
    line: usize,
    words: Vec<String>,
}

struct Named {
    name: String,
    value: String,
    role: Role,
    rect: Rect,
    on: bool,
    marked: bool,
    /// Part of a dialog or a list that is open over the page.
    over: bool,
}

/// A page that is being turned, frame by frame.
struct Turn {
    /// The pictures so far, by their number, and how many were asked for.
    shots: Arc<Mutex<std::collections::BTreeMap<u32, egui::ColorImage>>>,
    asked: u32,
    since: Instant,
}

impl Turn {
    /// Asks for a picture of the next frame.
    fn look(&mut self, ctx: &Context) {
        let (shots, n, again) = (self.shots.clone(), self.asked, ctx.clone());
        self.asked += 1;
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |picture| {
            shots.lock().unwrap().insert(n, (*picture).clone());
            again.request_repaint();
        })));
    }
}

/// How many frames are looked at after a click. A fade of a tenth of a second would show in them.
const FRAMES: u32 = 14;

pub struct Driver {
    steps: VecDeque<Step>,
    /// The test folder, which the paths in a script start from.
    places: PathBuf,
    out: PathBuf,
    log: std::fs::File,
    start: Instant,
    /// When the current step began.
    since: Instant,
    entered: bool,
    named: Vec<Named>,
    /// Events still to come, one frame each.
    queue: VecDeque<Vec<Event>>,
    /// Frames to let pass before the next step looks at the screen.
    settle: u32,
    /// Where the thing to click was a frame ago. It is clicked once it stands still.
    stood: Option<Rect>,
    shots: u32,
    shot: Option<Arc<AtomicBool>>,
    mouse: Pos2,
    screen: Rect,
    /// While it only waits: until when, and how many frames were drawn since.
    idle: Option<(Instant, u32)>,
    /// While its pace is taken: since when, the frames so far, when the last one was and the longest wait.
    pace: Option<(Instant, u32, Instant, Duration)>,
    turn: Option<Turn>,
    /// What it was drawn for then, and how often.
    causes: std::collections::BTreeMap<String, u32>,
    done: bool,
    /// The last word is written.
    said: bool,
    /// The launcher opened once more.
    again: Option<std::process::Child>,
}

impl Driver {
    pub fn new(script: &Path, out: &Path, places: &Path) -> Result<Driver, String> {
        let text = std::fs::read_to_string(script).map_err(|e| format!("{}: {e}", script.display()))?;
        let mut steps = VecDeque::new();
        for (i, l) in text.lines().enumerate() {
            let words = split(l).map_err(|e| format!("{} line {}: {e}", script.display(), i + 1))?;
            if !words.is_empty() {
                steps.push_back(Step { line: i + 1, words });
            }
        }
        std::fs::create_dir_all(out.join("shots")).map_err(|e| e.to_string())?;
        let log = std::fs::File::create(out.join("run.log")).map_err(|e| e.to_string())?;
        let now = Instant::now();
        Ok(Driver {
            steps,
            places: places.to_path_buf(),
            out: out.to_path_buf(),
            log,
            start: now,
            since: now,
            entered: false,
            named: Vec::new(),
            queue: VecDeque::new(),
            settle: 3,
            stood: None,
            shots: 0,
            shot: None,
            mouse: pos2(-10.0, -10.0),
            screen: Rect::NOTHING,
            idle: None,
            pace: None,
            turn: None,
            causes: Default::default(),
            done: false,
            said: false,
            again: None,
        })
    }

    fn say(&mut self, text: &str) {
        let line = format!("[{:>7.2}] {text}", self.start.elapsed().as_secs_f32());
        println!("{line}");
        _ = writeln!(self.log, "{line}");
    }

    /// Everything on the screen with a name.
    fn read_names(&mut self, output: &FullOutput) {
        let Some(update) = &output.platform_output.accesskit_update else { return };
        let scale = output.pixels_per_point;
        self.named.clear();
        let nodes: &Vec<(NodeId, Node)> = &update.nodes;
        let mut over: HashSet<NodeId> = HashSet::new();
        let mut open: Vec<NodeId> = nodes.iter().filter(|(_, n)| n.role() == Role::Dialog).map(|(id, _)| *id).collect();
        while let Some(id) = open.pop() {
            if over.insert(id)
                && let Some((_, n)) = nodes.iter().find(|(i, _)| *i == id)
            {
                open.extend(n.children());
            }
        }
        for (id, n) in nodes {
            let Some(b) = n.bounds() else { continue };
            let name = n.label().or_else(|| n.value()).unwrap_or_default().to_owned();
            if name.is_empty() {
                continue;
            }
            let k = f64::from(scale);
            let rect = Rect::from_min_max(pos2((b.x0 / k) as f32, (b.y0 / k) as f32), pos2((b.x1 / k) as f32, (b.y1 / k) as f32));
            let on = n.is_selected() == Some(true) || n.toggled() == Some(Toggled::True);
            self.named.push(Named { name, value: n.value().unwrap_or_default().to_owned(), role: n.role(), rect, on, marked: *id == update.focus, over: over.contains(id) });
        }
    }

    /// The nth thing with a name. `*` stands for anything. A script has the English names, in every language.
    fn find(&self, name: &str, n: usize) -> Option<&Named> {
        let here = name.split(", ").map(launcher_core::words::say).collect::<Vec<_>>().join(", ");
        // Paths are written with / in a script, on every system.
        let fits = |t: &str| {
            let t = t.replace('\\', "/");
            fits(name, &t) || fits(&here, &t)
        };
        let mut all: Vec<&Named> = self.named.iter().filter(|x| fits(&x.name) || (!x.value.is_empty() && fits(&x.value))).collect();
        // What is open over the page comes first, then a button before the words of the same name,
        // then from top to bottom and left to right.
        all.sort_by(|a, b| {
            let words = |x: &Named| matches!(x.role, Role::Label | Role::TextRun | Role::Unknown | Role::GenericContainer);
            b.over.cmp(&a.over).then(words(a).cmp(&words(b))).then(a.rect.center().y.total_cmp(&b.rect.center().y)).then(a.rect.center().x.total_cmp(&b.rect.center().x))
        });
        all.get(n.saturating_sub(1)).copied()
    }

    fn next(&mut self) {
        self.steps.pop_front();
        self.entered = false;
        self.stood = None;
        self.since = Instant::now();
        self.settle = 2;
        // The launcher may be gone before that step begins.
        if self.steps.front().is_some_and(|s| s.words[0] == "closes") {
            self.last_word();
        }
    }

    /// Tells a script that went through from one that ended early.
    fn last_word(&mut self) {
        if !std::mem::replace(&mut self.said, true) {
            self.say("done");
        }
    }

    fn fail(&mut self, ctx: &Context, why: &str) {
        let step = self.steps.front().map(|s| format!("line {}: {}", s.line, s.words.join(" "))).unwrap_or_default();
        self.say(&format!("FAILED at {step}: {why}"));
        let names: Vec<String> = self.named.iter().map(|n| format!("{:?} {:?}{}", n.role, n.name, if n.marked { " (marked)" } else if n.on { " (on)" } else { "" })).collect();
        self.say(&format!("on the screen: {}", names.join(", ")));
        RESULT.store(1, Ordering::Relaxed);
        self.steps.clear();
        self.take_shot(ctx, "failed");
    }

    fn take_shot(&mut self, ctx: &Context, name: &str) {
        self.shots += 1;
        let path = self.out.join("shots").join(format!("{:02}-{name}.png", self.shots));
        let ready = Arc::new(AtomicBool::new(false));
        self.shot = Some(ready.clone());
        let again = ctx.clone();
        ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |picture| {
            let [w, h] = picture.resolution();
            let bytes: Vec<u8> = picture.as_raw().chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
            if let Err(e) = image::save_buffer(&path, &bytes, w as u32, h as u32, image::ColorType::Rgb8) {
                println!("the picture could not be saved: {e}");
            }
            ready.store(true, Ordering::Relaxed);
            again.request_repaint();
        })));
    }

    /// Clicks and looks at every frame that follows. Says how it went once it is over.
    fn turning(&mut self, ctx: &Context, name: &str) -> Option<Result<String, String>> {
        let calm = crate::art::LOADING.load(Ordering::SeqCst) == 0;
        let Some(turn) = &mut self.turn else {
            // The mouse goes there first, and everything comes to rest.
            let Some(at) = self.find(name, 1).map(|x| x.rect.center()) else {
                return (self.since.elapsed() > Duration::from_secs(5)).then(|| Err("nothing has that name".into()));
            };
            if self.mouse != at {
                self.move_to(at);
                self.since = Instant::now();
            } else if !calm {
                self.since = Instant::now();
            } else if self.since.elapsed() > Duration::from_millis(500) {
                self.turn = Some(Turn { shots: Arc::default(), asked: 0, since: Instant::now() });
            }
            return None;
        };
        // One as it was, one of every frame from the press on, and one when all is at rest.
        if turn.asked <= FRAMES {
            if turn.asked == 1 {
                for pressed in [true, false] {
                    self.queue.push_back(vec![Event::PointerButton { pos: self.mouse, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }]);
                }
            }
            turn.look(ctx);
            (turn.since, self.settle) = (Instant::now(), 0);
            return None;
        }
        if turn.asked == FRAMES + 1 {
            if !calm {
                turn.since = Instant::now();
            } else if turn.since.elapsed() > Duration::from_millis(600) {
                turn.look(ctx);
            }
            return None;
        }
        let shots = turn.shots.lock().unwrap();
        if (shots.len() as u32) < turn.asked {
            return None;
        }
        let (old, new) = (&shots[&0], &shots[&(FRAMES + 1)]);
        let whole = apart(old, new);
        // Which of the two each frame is, by the share of it that is something else. A light that comes up under the
        // mouse is less than that.
        let seen: Vec<(f32, f32)> = (1..=FRAMES).map(|n| (apart(&shots[&n], old), apart(&shots[&n], new))).collect();
        let same = (whole / 4.0).min(0.02);
        let first = seen.iter().position(|(_, new)| *new < same);
        let told = seen.iter().map(|(old, new)| format!("{:.1}/{:.1}", old * 100.0, new * 100.0)).collect::<Vec<_>>().join(" ");
        Some(match first {
            _ if whole < 0.005 => Err("the page stayed the same".into()),
            // The first frame may have the press alone, and the next one has the click.
            Some(n) if n <= 1 && seen[..n].iter().all(|(old, _)| *old < same) && seen[n..].iter().all(|(_, new)| *new < same) => Ok(format!("there at once ({told})")),
            _ => Err(format!("something else was seen on the way, in percent apart from the old and the new page in each frame {told}")),
        })
    }

    fn move_to(&mut self, to: Pos2) {
        // Two moves, as a real mouse never jumps onto a button in one.
        let half = self.mouse + (to - self.mouse) * 0.5;
        self.queue.push_back(vec![Event::PointerMoved(half)]);
        self.queue.push_back(vec![Event::PointerMoved(to)]);
        self.mouse = to;
    }

    fn click(&mut self, at: Pos2) {
        self.move_to(at);
        for pressed in [true, false] {
            self.queue.push_back(vec![Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }]);
        }
    }

    fn finish(&mut self) {
        self.done = true;
        self.last_word();
    }

    /// Looks at the screen and does what the current step asks for.
    fn step(&mut self, ctx: &Context) {
        if let Some(ready) = &self.shot {
            if ready.load(Ordering::Relaxed) {
                self.shot = None;
                if self.steps.is_empty() {
                    self.finish();
                }
            }
            return;
        }
        if self.settle > 0 {
            self.settle -= 1;
            return;
        }
        if !self.queue.is_empty() {
            return;
        }
        let Some(step) = self.steps.front() else {
            self.finish();
            return;
        };
        let words = step.words.clone();
        let word = |i: usize| words.get(i).map(String::as_str).unwrap_or("");
        let number = |i: usize| word(i).parse::<f32>().ok();
        if !self.entered {
            // The first one waits for the window, which takes a while for a program Windows has never seen.
            (self.entered, self.since) = (true, Instant::now());
            self.say(&words.join(" "));
        }
        let waited = self.since.elapsed();
        match word(0) {
            "size" => {
                let (w, h) = (number(1).unwrap_or(1200.0), number(2).unwrap_or(780.0));
                // As large as on the player's screen, however large everything in it is.
                let zoom = ctx.zoom_factor();
                if (self.screen.width() * zoom - w).abs() < 2.0 && (self.screen.height() * zoom - h).abs() < 2.0 {
                    self.next();
                } else if waited > Duration::from_secs(5) {
                    let is = self.screen.size();
                    self.fail(ctx, &format!("the window is {} by {}", is.x, is.y));
                } else {
                    ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(w, h) / zoom));
                    self.settle = 4;
                }
            }
            "scale" => {
                ctx.set_zoom_factor(number(1).unwrap_or(1.0));
                self.next();
                self.settle = 6;
            }
            "wait" => match self.find(word(1), 1) {
                Some(_) => self.next(),
                None if waited > Duration::from_secs_f32(number(2).unwrap_or(10.0)) => self.fail(ctx, "it never came"),
                None => {}
            },
            "gone" => match self.find(word(1), 1) {
                None => self.next(),
                Some(_) if waited > Duration::from_secs_f32(number(2).unwrap_or(10.0)) => self.fail(ctx, "it never went"),
                Some(_) => {}
            },
            "click" | "hover" => {
                let n = number(2).map_or(1, |n| n as usize);
                match self.find(word(1), n).map(|x| x.rect) {
                    // Nobody hits what is still on its way.
                    Some(r) if self.stood != Some(r) && waited < Duration::from_secs(5) => self.stood = Some(r),
                    Some(r) if self.screen.expand(1.0).contains(r.center()) => {
                        self.next();
                        if words[0] == "click" { self.click(r.center()) } else { self.move_to(r.center()) }
                        self.settle = 6;
                    }
                    Some(_) if waited > Duration::from_secs(5) => self.fail(ctx, "it is outside the window"),
                    None if waited > Duration::from_secs(5) => self.fail(ctx, "nothing has that name"),
                    _ => {}
                }
            }
            "turns" => match self.turning(ctx, word(1)) {
                None => {}
                Some(done) => {
                    self.turn = None;
                    match done {
                        Ok(said) => {
                            self.say(&said);
                            self.next();
                        }
                        Err(why) => self.fail(ctx, &why),
                    }
                }
            },
            "key" => match Key::from_name(word(1)) {
                Some(key) => {
                    self.next();
                    let event = |pressed| Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: Modifiers::NONE };
                    self.queue.push_back(vec![event(true)]);
                    self.queue.push_back(vec![event(false)]);
                    self.settle = 4;
                }
                None => self.fail(ctx, "there is no such key"),
            },
            "pad" => match words[1..].iter().map(|w| button(w)).collect::<Option<Vec<_>>>() {
                Some(all) => {
                    let n = all.len() as u32;
                    PRESSES.lock().unwrap().extend(all);
                    self.next();
                    // Each one is pressed and let go on the controller's own thread.
                    self.settle = 12 * n + 6;
                }
                None => self.fail(ctx, "there is no such button"),
            },
            "type" => {
                let text = word(1).to_owned();
                self.next();
                self.queue.push_back(vec![Event::Text(text)]);
            }
            "scroll" => {
                let by = number(1).unwrap_or(-300.0);
                self.next();
                self.move_to(self.screen.center());
                self.queue.push_back(vec![Event::MouseWheel { unit: MouseWheelUnit::Point, delta: vec2(0.0, by), phase: TouchPhase::Move, source: MouseWheelSource::Unknown, modifiers: Modifiers::NONE }]);
                self.settle = 30;
            }
            // Scrolls up and down for two seconds, and says how many frames there were.
            "pace" => {
                let now = Instant::now();
                let (since, frames, last, longest) = self.pace.unwrap_or((now, 0, now, Duration::ZERO));
                if self.pace.is_none() {
                    self.move_to(self.screen.center());
                }
                self.pace = Some((since, frames + 1, now, longest.max(now - last)));
                let gone = now - since;
                if gone > Duration::from_secs(2) {
                    self.pace = None;
                    self.say(&format!("{} {:.0} frames a second, the longest took {} ms", word(1), f64::from(frames) / gone.as_secs_f64(), longest.as_millis()));
                    return self.next();
                }
                let by = if (gone.as_millis() / 400).is_multiple_of(2) { -24.0 } else { 24.0 };
                self.queue.push_back(vec![Event::MouseWheel { unit: MouseWheelUnit::Point, delta: vec2(0.0, by), phase: TouchPhase::Move, source: MouseWheelSource::Unknown, modifiers: Modifiers::NONE }]);
                ctx.request_repaint();
            }
            "expect" => match self.find(word(1), 1) {
                Some(_) => self.next(),
                None => self.fail(ctx, "it isn't there"),
            },
            "never" => match self.find(word(1), 1) {
                None => self.next(),
                Some(_) => self.fail(ctx, "it is there"),
            },
            "chosen" => match self.find(word(1), 1) {
                Some(x) if x.on => self.next(),
                Some(_) => self.fail(ctx, "it isn't chosen"),
                None => self.fail(ctx, "it isn't there"),
            },
            // Several may have that name.
            "marked" => match (1..).map_while(|n| self.find(word(1), n)).any(|x| x.marked) {
                true => self.next(),
                false => {
                    let is = self.named.iter().find(|x| x.marked).map(|x| x.name.clone());
                    self.fail(ctx, &format!("the mark is on {is:?}"));
                }
            },
            "shot" => {
                // Long enough for every soft movement on the screen to come to rest, and for the
                // pictures that are still on their way.
                if crate::art::LOADING.load(Ordering::SeqCst) > 0 {
                    self.since = Instant::now();
                } else if waited > Duration::from_millis(400) {
                    let name = word(1).to_owned();
                    self.next();
                    self.take_shot(ctx, &name);
                }
            }
            "glance" => {
                let name = word(1).to_owned();
                self.next();
                self.settle = 0;
                self.take_shot(ctx, &name);
            }
            "answer" => {
                *crate::dialogs::READY.lock().unwrap() = Some(self.places.join(word(1)).components().collect());
                self.next();
            }
            "file" => {
                let path = newest(&self.places, word(1));
                let there = if word(2).is_empty() { path.exists() } else { std::fs::read(&path).is_ok_and(|b| String::from_utf8_lossy(&b).contains(word(2))) };
                if there {
                    self.next();
                } else if waited > Duration::from_secs_f32(number(3).unwrap_or(2.0)) {
                    self.fail(ctx, if path.exists() { "it doesn't hold that" } else { "it isn't there" });
                }
            }
            "no-file" => {
                if !self.places.join(word(1)).exists() {
                    self.next();
                } else if waited > Duration::from_secs(2) {
                    self.fail(ctx, "it is there");
                }
            }
            "append" => {
                let path = self.places.join(word(1));
                _ = path.parent().map(std::fs::create_dir_all);
                let done = std::fs::OpenOptions::new().create(true).append(true).open(path).and_then(|mut f| writeln!(f, "{}", word(2)));
                match done {
                    Ok(()) => self.next(),
                    Err(e) => self.fail(ctx, &e.to_string()),
                }
            }
            "remove" => {
                // Never anything outside the test folder, however the name is written.
                let inside = !word(1).is_empty() && Path::new(word(1)).components().all(|c| matches!(c, std::path::Component::Normal(_)));
                let path = self.places.join(word(1));
                let done = match inside {
                    false => Err(std::io::Error::other("that isn't a name in the test folder")),
                    true if path.is_dir() => std::fs::remove_dir_all(&path),
                    true => std::fs::remove_file(&path),
                };
                match done {
                    Ok(()) => self.next(),
                    Err(e) => self.fail(ctx, &e.to_string()),
                }
            }
            "start" => {
                let program = self.places.join(word(1)).components().collect::<PathBuf>();
                let folder = |n: &str| self.places.join(n);
                let done = std::process::Command::new(&program).current_dir(program.parent().unwrap_or(&self.places)).env("APPDATA", folder("roaming")).env("LOCALAPPDATA", folder("local")).spawn();
                match done {
                    Ok(_) => self.next(),
                    Err(e) => self.fail(ctx, &format!("{}: {e}", program.display())),
                }
            }
            "closes" => {
                if waited > Duration::from_secs_f32(number(1).unwrap_or(30.0)) {
                    self.fail(ctx, "it is still open");
                }
            }
            "close-game" => {
                CLOSE_GAME.store(true, Ordering::Relaxed);
                self.next();
            }
            "crash" => {
                self.last_word();
                crate::graphics::crash();
            }
            "panics" => {
                self.last_word();
                panic!("a script wanted it");
            }
            "lose-card" => {
                self.next();
                if let Err(e) = lose_card() {
                    self.fail(ctx, &e);
                }
            }
            "open-again" => {
                match self.again.as_mut().map(std::process::Child::try_wait) {
                    // With a script that says nothing, so it stays behind and closes if it doesn't go.
                    None => match open_again(&self.places, &self.out, word(1)) {
                        Ok(child) => self.again = Some(child),
                        Err(e) => self.fail(ctx, &format!("it can't be started: {e}")),
                    },
                    Some(Ok(Some(ended))) if ended.success() => {
                        self.again = None;
                        self.next();
                    }
                    Some(Ok(None)) if waited < Duration::from_secs(10) => {}
                    _ => self.fail(ctx, "the second one didn't go by itself"),
                }
            }
            "tell" => match tell(word(1)) {
                Ok(()) => self.next(),
                Err(e) => self.fail(ctx, &e),
            },
            "idle" => match self.idle {
                None => self.idle = Some((Instant::now() + Duration::from_millis(number(1).unwrap_or(3000.0) as u64), 0)),
                Some((until, frames)) if Instant::now() < until => {
                    self.idle = Some((until, frames + 1));
                    for c in ctx.repaint_causes() {
                        *self.causes.entry(format!("{}:{} {}", c.file, c.line, c.reason)).or_default() += 1;
                    }
                }
                Some((_, frames)) => {
                    self.idle = None;
                    self.say(&format!("{frames} frames while idle"));
                    if frames > 20 {
                        let causes = std::mem::take(&mut self.causes);
                        self.say(&format!("drawn because of {causes:?}"));
                    }
                    // The blink of a control coming to rest is fine, drawing on and on isn't.
                    if frames > 20 { self.fail(ctx, "the launcher doesn't come to rest") } else { self.next() }
                }
            },
            "sleep" => {
                if waited > Duration::from_millis(number(1).unwrap_or(500.0) as u64) {
                    self.next();
                }
            }
            other => {
                let other = other.to_owned();
                self.fail(ctx, &format!("there is no step called {other}"));
            }
        }
    }
}

/// Whether a text is what a name says, where each `*` in the name stands for anything.
fn fits(name: &str, text: &str) -> bool {
    let Some((first, rest)) = name.split_once('*') else { return name == text };
    let Some(mut left) = text.strip_prefix(first) else { return false };
    let mut parts: Vec<&str> = rest.split('*').collect();
    let last = parts.pop().unwrap_or("");
    for p in parts {
        let Some(at) = left.find(p) else { return false };
        left = &left[at + p.len()..];
    }
    left.ends_with(last)
}

/// The share of two pictures that isn't the same to the eye.
fn apart(a: &egui::ColorImage, b: &egui::ColorImage) -> f32 {
    if a.resolution() != b.resolution() {
        return 1.0;
    }
    let other = a.as_raw().chunks_exact(4).zip(b.as_raw().chunks_exact(4)).filter(|(x, y)| x.iter().zip(*y).any(|(p, q)| p.abs_diff(*q) > 12)).count();
    other as f32 / (a.as_raw().len() / 4).max(1) as f32
}

/// A path in which a folder called `*` is the one that was written in last.
fn newest(root: &Path, path: &str) -> PathBuf {
    path.split('/').fold(root.to_path_buf(), |at, part| {
        let last = || std::fs::read_dir(&at).ok()?.flatten().filter(|e| e.path().is_dir()).filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).max().map(|(_, p)| p);
        if part == "*" { last().unwrap_or_else(|| at.join(part)) } else { at.join(part) }
    })
}

fn open_again(places: &Path, out: &Path, words: &str) -> std::io::Result<std::process::Child> {
    let script = out.join("again.run");
    std::fs::write(&script, "")?;
    std::process::Command::new(std::env::current_exe()?).arg("--test").arg(places).arg("--script").arg(&script).arg("--out").arg(out.join("again")).args(words.split_whitespace()).spawn()
}

/// Takes the graphics card away from this program, and only from this one.
#[cfg(windows)]
fn lose_card() -> Result<(), String> {
    use windows::Win32::Graphics::Direct3D12::ID3D12Device5;
    use windows::core::Interface as _;
    let device = DEVICE.lock().unwrap().clone().ok_or("nothing is drawn yet")?;
    let raw = unsafe { device.as_hal::<eframe::wgpu::hal::api::Dx12>() }.ok_or("it isn't drawn with DirectX 12")?;
    unsafe { raw.raw_device().cast::<ID3D12Device5>().map_err(|e| e.to_string())?.RemoveDevice() };
    Ok(())
}

#[cfg(not(windows))]
fn lose_card() -> Result<(), String> {
    Err("not on this system yet".into())
}

/// Asks the stand-in for GitHub to change something.
fn tell(what: &str) -> Result<(), String> {
    use std::io::Read as _;
    let args: Vec<String> = std::env::args().collect();
    let base = args.iter().position(|a| a == "--github").and_then(|i| args.get(i + 1)).ok_or("there is no stand-in for GitHub")?;
    let mut s = std::net::TcpStream::connect(base.trim_start_matches("http://")).map_err(|e| e.to_string())?;
    write!(s, "GET /tell/{} HTTP/1.1\r\nHost: test\r\nConnection: close\r\n\r\n", what.replace(' ', "%20")).map_err(|e| e.to_string())?;
    let mut answer = String::new();
    s.read_to_string(&mut answer).map_err(|e| e.to_string())?;
    if answer.starts_with("HTTP/1.1 200") { Ok(()) } else { Err(answer.lines().last().unwrap_or("").to_owned()) }
}

/// Words, with "quoted ones" kept whole. A # starts a remark.
fn split(line: &str) -> Result<Vec<String>, &'static str> {
    let (mut words, mut word, mut quoted, mut any) = (Vec::new(), String::new(), false, false);
    for c in line.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            '#' if !quoted => break,
            c if c.is_whitespace() && !quoted => {
                if any || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                    any = false;
                }
            }
            c => word.push(c),
        }
    }
    if quoted {
        return Err("a quote is never closed");
    }
    if any || !word.is_empty() {
        words.push(word);
    }
    Ok(words)
}

impl egui::Plugin for DriverPlugin {
    fn debug_name(&self) -> &'static str {
        "scripted run"
    }

    fn input_hook(&mut self, _: &Context, input: &mut RawInput) {
        let mut d = self.0.lock().unwrap();
        input.events.clear();
        input.focused = true;
        if let Some(r) = input.screen_rect {
            d.screen = r;
        }
        input.events.append(&mut BY_PAD.lock().unwrap());
        if let Some(events) = d.queue.pop_front() {
            input.events.extend(events);
        }
    }

    fn output_hook(&mut self, ctx: &Context, output: &mut FullOutput) {
        let mut d = self.0.lock().unwrap();
        // The pointer belongs to the owner: the window may not change how it looks or where it is.
        output.platform_output.cursor_icon = egui::CursorIcon::Default;
        output.platform_output.commands.clear();
        d.read_names(output);
        d.step(ctx);
        if d.done {
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
        match d.idle {
            Some((until, _)) => ctx.request_repaint_after(until.saturating_duration_since(Instant::now()) + Duration::from_millis(5)),
            None => ctx.request_repaint_after(Duration::from_millis(16)),
        }
    }
}

pub struct DriverPlugin(pub Mutex<Driver>);

#[cfg(test)]
mod tests {
    use super::{fits, split};

    #[test]
    fn a_star_stands_for_anything() {
        for (name, text, yes) in [("a", "a", true), ("a", "ab", false), ("a*", "abc", true), ("*c", "abc", true), ("*b*", "abc", true), ("a*c", "abc", true), ("a*b*c", "axbxc", true), ("a*c", "abd", false), ("*", "", true), ("ab*bc", "abc", false)] {
            assert_eq!(fits(name, text), yes, "{name} {text}");
        }
    }

    #[test]
    fn lines_are_split_into_words() {
        let s = |t: &str| split(t).unwrap();
        assert_eq!(s(r#"click "Demon's Souls, Not installed" 2  # the card"#), ["click", "Demon's Souls, Not installed", "2"]);
        assert_eq!(s(r#"type """#), ["type", ""]);
        assert!(s("   # only a remark").is_empty());
        assert!(split(r#"wait "never closed"#).is_err());
    }
}
