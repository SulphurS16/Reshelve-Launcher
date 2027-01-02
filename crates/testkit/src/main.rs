//! Runs scripts through the real launcher, each in a folder of its own under `local/runs`.
//!
//! ```text
//! launcher-test run scripts/runs/library.run [more.run ...] [--release] [--one]
//! launcher-test fill scripts/look.run local/look
//! ```
//!
//! Up to six run at the same time, each with a launcher and a folder of its own. `--one` runs one after the
//! other.
//!
//! `fill` only prepares a test folder as such a script asks, for somebody to look around in it
//! (`launcher --test local/look`).
//!
//! Lines of a script that start with `#!` prepare its run:
//!
//! ```text
//! #! github 1.0.0                    the stand-in for GitHub, with this version of its fake port
//! #! size 20000000                   the bytes of that port's download
//! #! tell cut 2000000                something the stand-in does from the start (github.rs)
//! #! games 15                        so many made-up games more, for a library with many. Beside the fake port, or
//!                                    beside the real ones with `packages`
//! #! there glasswater 0.9.0          one of them is there, in this version. GitHub has 1.0.0 of each
//! #! not-out amberhollow              one of them is still to come
//! #! own 0.9.0                       the launcher runs as a release of its own, and this version of it is at the
//!                                    stand-in for GitHub
//! #! discord                         a stand-in for Discord, which writes discord.log beside the pictures
//! #! with-game                       that port wants a game's folder, one with a game.txt and an update.txt
//! #! picks                           that port picks its first settings only as it starts
//! #! made-up regaliant drive/game    a copy of a real port's game with nothing in it, that passes for one
//! #! unzipped 1.0.0 downloads/Port   a copy of the fake port unzipped by hand
//! #! release X-1.0.zip downloads/X    a real port's release, kept in local/downloads/ports
//! #! packages                        the stand-in for GitHub, with the real ports' finished packages
//! #! package sotc home/Games/SOTC     one of them, unzipped by hand
//! #! write roaming/a.txt | words     a file, `\\n` starts a new line
//! #! sample shots | pictures/Shots   a copy of something kept in local/samples
//! #! play --control | {places}/c.txt  more arguments for the games it starts
//! #! move home/a | home/b           a file goes elsewhere, and `copy` has it in both places
//! #! args --play testport            more words for the launcher itself
//! #! ask                             GitHub is really asked. Else its last answer is used, which spares it
//! #! coming SulphurS16/ISS-Port      that port isn't out yet, whatever GitHub said last
//! #! minutes 10                      longest time
//! #! each cut 100 | It is broken      the script once for each such line, as {this} and {that}, and {third} and
//!                                    {fourth} where there are more
//! ```
//!
//! Where the finished packages are, `local/packages/list.txt` says, a line for each, `<id> | <repository> |
//! <zip> | <the text of its page>`, and `nvidia | <folder>` for NVIDIA's own files. `local/packages/<id>` is the
//! same package unpacked. Its files are only linked into a run's folder, which takes no room.
//!
//! In a script `{ago 3600}` is the time so many seconds ago, `{places}` the test folder, `{id}` the name
//! of the launcher's own folders, and `{first game.txt}` the first line of a file in local/samples.
//!
//! A line `restart` closes the launcher and starts it again, with everything as it was left. With `restart dies`
//! that start is meant to come to nothing.
//!
//! With `#! own` a launcher that ends for another one to take over is waited for together with that one.
//!
//! `launcher-test broken` runs a program with a graphics driver that doesn't work (broken_driver.rs).
//!
//! A run's folder holds `places` (everything the launcher thinks is the player's PC), `shots` (the
//! pictures), `run.log` (each step) and `launcher.log`. A run that hangs is stopped after its time.

#[cfg(windows)]
mod broken_driver;
mod discord;
mod github;
mod pack;

use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use github::{Github, Package, make_zip};
use launcher_core::branding::ID;
use launcher_core::platform::Places;

/// What a launcher ends with that another one took over from (`handover.rs`).
const TAKEN_OVER: i32 = 75;
/// Longest time for one script, unless it asks for more.
const MINUTES: u64 = 3;

fn project() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap().to_path_buf()
}

fn main() -> ExitCode {
    let all: Vec<String> = std::env::args().skip(1).collect();
    let release = all.iter().any(|a| a == "--release");
    let at_once = if all.iter().any(|a| a == "--one") { 1 } else { 6 };
    let scripts: Vec<&String> = all.iter().skip(1).filter(|a| !a.starts_with("--")).collect();
    if let [word, script, folder] = all.as_slice()
        && word == "fill"
    {
        let to = std::path::absolute(folder).unwrap_or_else(|_| PathBuf::from(folder));
        // What somebody did in there, such as the shaders they had made, and the logs that say how it went.
        if std::fs::read_dir(&to).is_ok_and(|mut d| d.next().is_some()) {
            eprintln!("{}: somebody may have used it already. Read what it holds, then take it away or name another one", to.display());
            return ExitCode::from(1);
        }
        let done = std::fs::read_to_string(script).map_err(|e| e.to_string()).and_then(|t| prepare(&fill(&t, &to)?, &to, None));
        return match done {
            Ok(_) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{script}: {e}");
                ExitCode::from(1)
            }
        };
    }
    #[cfg(windows)]
    if all.first().is_some_and(|w| w == "broken") {
        return match broken_driver::run(&all[1..]) {
            Ok(_) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                ExitCode::from(1)
            }
        };
    }
    let said = match all.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["key"] => Some(pack::key(&project()).map(|k| vec![format!("update_key = {k:?}")])),
        ["pack", folder] => Some(pack::pack(&project(), Path::new(folder)).map(|made| made.iter().map(|p| p.display().to_string()).collect())),
        _ => None,
    };
    if let Some(said) = said {
        return match said {
            Ok(lines) => {
                println!("{}", lines.join("\n"));
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e}");
                ExitCode::from(1)
            }
        };
    }
    if all.first().map(String::as_str) != Some("run") || scripts.is_empty() {
        eprintln!("launcher-test run <script> [<script> ...] [--release] [--one]\nlauncher-test key\nlauncher-test pack <folder>");
        return ExitCode::from(2);
    }
    let program = project().join("target").join(if release { "release" } else { "debug" }).join(format!("launcher{}", std::env::consts::EXE_SUFFIX));
    if !program.is_file() {
        eprintln!("build the launcher first: {} isn't there", program.display());
        return ExitCode::from(2);
    }
    // The finished program doesn't know a script, and says so in a message in front of everybody.
    if release && !std::fs::read(&program).is_ok_and(|b| b.windows(pack::DRIVER.len()).any(|w| w == pack::DRIVER.as_bytes())) {
        eprintln!("{} has no scripted runs in it. Build it with: sh scripts/package.sh try", program.display());
        return ExitCode::from(2);
    }
    let mut wanted = VecDeque::new();
    for s in scripts {
        let text = match std::fs::read_to_string(s) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("{s}: {e}");
                return ExitCode::from(2);
            }
        };
        for (what, text) in each(&text) {
            wanted.push_back((s.clone(), what, text));
        }
    }
    let at_once = at_once.min(wanted.len());
    let (wanted, failed) = (Mutex::new(wanted), AtomicUsize::new(0));
    std::thread::scope(|threads| {
        for _ in 0..at_once {
            threads.spawn(|| {
                loop {
                    let Some((s, what, text)) = wanted.lock().unwrap().pop_front() else { return };
                    let name = format!("{s}{}", what.as_ref().map(|w| format!(" ({w})")).unwrap_or_default());
                    match run(&program, Path::new(&s), what.as_deref(), &text) {
                        Ok(folder) => println!("ok      {name}   {}", folder.display()),
                        Err(e) => {
                            println!("FAILED  {name}   {e}");
                            failed.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                }
            });
        }
    });
    ExitCode::from(u8::from(failed.into_inner() > 0))
}

/// A script with lines `#! each <this> | <that>` runs once for each of them, with `{this}` and
/// `{that}` filled in, and `{third}` and `{fourth}`.
fn each(text: &str) -> Vec<(Option<String>, String)> {
    let all: Vec<Vec<&str>> = text.lines().filter_map(|l| l.strip_prefix("#! each ")).map(|l| l.split('|').map(str::trim).collect()).collect();
    if all.is_empty() {
        return vec![(None, text.to_owned())];
    }
    let word = |all: &[&str], i: usize| all.get(i).copied().unwrap_or_default().to_owned();
    let filled = |a: &[&str]| ["{this}", "{that}", "{third}", "{fourth}"].iter().enumerate().fold(text.to_owned(), |t, (i, name)| t.replace(name, &word(a, i)));
    all.iter().map(|a| (Some(word(a, 0)), filled(a))).collect()
}

/// Fills in what stands in braces and is only known now.
fn fill(text: &str, places: &Path) -> Result<String, String> {
    let mut text = text.replace("{places}", &places.to_string_lossy().replace('\\', "/")).replace("{id}", ID);
    while let Some((before, after)) = text.split_once("{ago ") {
        let (n, rest) = after.split_once('}').ok_or("{ago is never closed")?;
        let at = jiff::Timestamp::now().as_second() - n.trim().parse::<i64>().map_err(|_| format!("{n} is no number of seconds"))?;
        text = format!("{before}{at}{rest}");
    }
    while let Some((before, after)) = text.split_once("{first ") {
        let (name, rest) = after.split_once('}').ok_or("{first is never closed")?;
        let file = project().join("local/samples").join(name);
        let words = std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?;
        text = format!("{before}{}{rest}", words.lines().next().unwrap_or("").trim().replace('\\', "/"));
    }
    Ok(text)
}

fn copy_all(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)?.flatten() {
            copy_all(&e.path(), &to.join(e.file_name()))?;
        }
        return Ok(());
    }
    std::fs::create_dir_all(to.parent().unwrap_or(to))?;
    std::fs::copy(from, to).map(|_| ())
}

/// The same without taking room for the files' contents, where the drive can do that.
fn link_all(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)?.flatten() {
        let (from, to) = (e.path(), to.join(e.file_name()));
        if from.is_dir() {
            link_all(&from, &to)?;
        } else if std::fs::hard_link(&from, &to).is_err() {
            std::fs::copy(&from, &to)?;
        }
    }
    Ok(())
}

/// The real ports' finished packages on this PC, and the folder with NVIDIA's files.
fn finished() -> Result<(Vec<Package>, Option<PathBuf>), String> {
    let list = project().join("local/packages/list.txt");
    let text = std::fs::read_to_string(&list).map_err(|e| format!("{}: {e}", list.display()))?;
    let (mut packages, mut nvidia) = (Vec::new(), None);
    for l in text.lines() {
        match l.split(" | ").map(str::trim).collect::<Vec<_>>()[..] {
            ["nvidia", folder] => nvidia = Some(PathBuf::from(folder)),
            [_, repository, zip, page] => packages.push(Package { repository: repository.to_owned(), zip: zip.into(), page: page.into() }),
            _ => {}
        }
    }
    Ok((packages, nvidia))
}

fn run(program: &Path, script: &Path, what: Option<&str>, text: &str) -> Result<PathBuf, String> {
    let script = script.to_path_buf();
    let mut name = script.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    if let Some(w) = what {
        name.extend(std::iter::once('-').chain(w.chars().map(|c| if c.is_alphanumeric() { c } else { '-' })));
    }
    let stamp = jiff::ZonedDateTime::now().strftime("%Y%m%d-%H%M%S");
    let runs = project().join("local").join("runs");
    std::fs::create_dir_all(&runs).map_err(|e| e.to_string())?;
    // Two runs that start in the same second must not share a folder.
    let free = |n: u32| runs.join(if n == 1 { format!("{stamp}-{name}") } else { format!("{stamp}-{name}-{n}") });
    let folder = (1..100).map(free).find(|f| std::fs::create_dir(f).is_ok()).ok_or("there is no place for the run")?;
    let places_root = folder.join("places");
    let _left = Left(places_root.clone());
    let text = &fill(text, &places_root)?;
    let command = prepare(text, &places_root, Some(&folder))?;
    let minutes = asked(text).iter().find(|(w, _)| *w == "minutes").and_then(|(_, m)| m.parse().ok()).unwrap_or(MINUTES);
    let places = Places::test(ID, &places_root);

    // A line `restart` closes the launcher and starts it again in the same folder.
    let text = text.replace("\nrestart dies\n", "\nrestart\n#! dies\n");
    let own = Some(places_root.join("home").join(ID).join(format!("{ID}{}", std::env::consts::EXE_SUFFIX))).filter(|p| p.is_file());
    let program = own.as_deref().unwrap_or(program);
    let parts: Vec<String> = text.split("\nrestart\n").map(str::to_owned).collect();
    for (i, part) in parts.iter().enumerate() {
        let out = if i == 0 { folder.clone() } else { folder.join(format!("part-{}", i + 1)) };
        let script = out.join("script.run");
        std::fs::create_dir_all(&out).and_then(|()| std::fs::write(&script, part)).map_err(|e| e.to_string())?;
        let mut child = Command::new(program).args(&command).arg("--script").arg(&script).arg("--out").arg(&out).stdout(Stdio::null()).spawn().map_err(|e| format!("it could not be started: {e}"))?;
        let mut ended = wait(&mut child, Duration::from_secs(60 * minutes));
        if let Some(own) = own.as_deref().and_then(Path::parent) {
            // Another version may have taken over, and goes on with the script or with one of its own.
            let since = Instant::now();
            while !launcher_core::platform::processes_in(own).is_empty() {
                if since.elapsed() > Duration::from_secs(40) {
                    return Err(format!("something still runs from {}", own.display()));
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            if std::fs::read_to_string(out.join("run.log")).is_ok_and(|l| l.contains("FAILED")) {
                return Err(format!("the other version failed, see {}", out.display()));
            }
            ended = ended.map(|code| if code == TAKEN_OVER { 0 } else { code });
        }
        _ = std::fs::copy(launcher_core::log::path(&places), out.join("launcher.log"));
        if part.contains("#! dies") {
            // The one that took over is meant to come to nothing too.
            if ended == Some(0) && std::fs::read_to_string(out.join("run.log")).is_ok_and(|l| l.contains("] done")) {
                return Err(format!("it was to die, see {}", out.display()));
            }
            continue;
        }
        match ended {
            Some(0) if std::fs::read_to_string(out.join("run.log")).is_ok_and(|l| l.lines().any(|l| l.ends_with("] done"))) => {}
            Some(0) => return Err(format!("it ended before its script did, see {}", out.display())),
            Some(code) => return Err(format!("ended with {code}, see {}", out.display())),
            None => return Err(format!("stopped after {minutes} minutes, see {}", out.display())),
        }
    }
    // The stand-in's answers aren't GitHub's, and neither is one that was changed.
    if !asked(&text).iter().any(|(w, _)| matches!(*w, "github" | "packages" | "coming")) {
        keep_answer(&places);
    }
    Ok(folder)
}

/// What a run started and left open is closed when the run is over, however it ended.
struct Left(PathBuf);

impl Drop for Left {
    fn drop(&mut self) {
        for p in launcher_core::platform::processes_in(&self.0) {
            println!("        closed what was left, {}", p.program.display());
            let id = p.id.to_string();
            let mut c = if cfg!(windows) { Command::new("taskkill") } else { Command::new("kill") };
            _ = c.args(if cfg!(windows) { vec!["/F", "/PID", &id] } else { vec!["-9", &id] }).stdout(Stdio::null()).stderr(Stdio::null()).status();
        }
    }
}

/// Lines that start with `#!` say what a run needs before the launcher starts.
fn asked(text: &str) -> Vec<(&str, &str)> {
    text.lines().filter_map(|l| l.strip_prefix("#! ")).map(|l| l.trim().split_once(' ').unwrap_or((l.trim(), ""))).collect()
}

/// Puts everything a script asks for into its test folder, and gives the launcher's arguments for it.
/// The stand-in for GitHub only comes with a run, whose folder is `folder`.
fn prepare(text: &str, places_root: &Path, folder: Option<&Path>) -> Result<Vec<OsString>, String> {
    let asked = asked(text);
    let first = |word: &str| asked.iter().find(|(w, _)| *w == word).map(|(_, v)| *v);
    Places::test(ID, places_root).prepare_test().map_err(|e| e.to_string())?;

    let mut command = vec![OsString::from("--test"), places_root.into()];
    let port = std::env::current_exe().unwrap_or_default().with_file_name(format!("fake-port{}", std::env::consts::EXE_SUFFIX));
    let port = || std::fs::read(&port).map_err(|e| format!("build the fake port first: {e}"));
    let size = first("size").and_then(|s| s.parse().ok()).unwrap_or(3_000_000);
    let packages = first("packages").is_some();
    if let (Some(_), Some(folder)) = (first("discord"), folder) {
        command.extend(["--discord".into(), discord::start(&folder.join("discord.log")).map_err(|e| e.to_string())?.into()]);
    }
    if first("github").is_none() && !packages && !text.lines().any(|l| l.trim() == "#! ask") {
        hand_over_answer(&Places::test(ID, places_root));
    }
    for (_, repository) in asked.iter().filter(|(w, _)| *w == "coming") {
        not_out(&Places::test(ID, places_root), repository).map_err(|e| e.to_string())?;
    }
    let coming: Vec<&str> = asked.iter().filter(|(w, _)| *w == "not-out").map(|(_, id)| *id).collect();
    let made_up = github::made_up(first("games").and_then(|n| n.parse().ok()).unwrap_or(0), &coming);
    for (_, what) in asked.iter().filter(|(w, _)| *w == "there") {
        let (id, version) = what.split_once(' ').ok_or("there <game> <version>")?;
        let one = made_up.iter().find(|m| m.id == id).ok_or(format!("there is no game {id}"))?;
        one.unzip(version, &port()?, &places_root.join("home/Games").join(&one.port)).map_err(|e| e.to_string())?;
    }
    // Beside the entries of the others.
    let more = |catalog: &Path, key: &str| -> Result<(), String> {
        let pictures = project().join("local/samples/games");
        let list = std::fs::read_to_string(catalog.join("ports.toml")).map_err(|e| e.to_string())?;
        let all: String = made_up.iter().map(|m| format!(", \"{}\"", m.id)).collect();
        std::fs::write(catalog.join("ports.toml"), list.replace(']', &format!("{all}]"))).map_err(|e| e.to_string())?;
        made_up.iter().try_for_each(|m| m.write_entry(catalog, &pictures, key)).map_err(|e| e.to_string())
    };
    if let (true, Some(folder)) = (packages, folder) {
        let (packages, nvidia) = finished()?;
        let github = Github::start("0.0.0", Vec::new(), 0, packages, nvidia, None, made_up.clone(), &folder.join("github.log")).map_err(|e| e.to_string())?;
        if !made_up.is_empty() {
            let catalog = folder.join("catalog");
            copy_all(&project().join("catalog"), &catalog).map_err(|e| e.to_string())?;
            more(&catalog, &github.public_key())?;
            command.extend(["--catalog".into(), catalog.into()]);
        }
        for (_, what) in asked.iter().filter(|(w, _)| *w == "tell") {
            github.tell(what)?;
        }
        command.extend(["--github".into(), github.base.clone().into()]);
    }
    let launcher = || std::fs::read(project().join("target/debug").join(format!("launcher{}", std::env::consts::EXE_SUFFIX))).map_err(|e| e.to_string());
    if first("own").is_some() {
        for (name, bytes) in github::own_files("0.1.0", &launcher()?, false) {
            let to = places_root.join("home").join(ID).join(name);
            std::fs::create_dir_all(to.parent().unwrap()).and_then(|()| std::fs::write(&to, bytes)).map_err(|e| e.to_string())?;
        }
    }
    if let (Some(version), Some(folder)) = (first("github"), folder) {
        let nvidia = finished().ok().and_then(|(_, n)| n);
        let own = first("own").map(|v| launcher().map(|p| (v.to_owned(), p))).transpose()?;
        if own.is_some() {
            command.push("--own-key".into());
        }
        let github = Github::start(version, port()?, size, Vec::new(), nvidia, own, made_up.clone(), &folder.join("github.log")).map_err(|e| e.to_string())?;
        for (_, what) in asked.iter().filter(|(w, _)| *w == "tell") {
            github.tell(what)?;
        }
        let catalog = folder.join("catalog");
        github.write_catalog(&catalog, first("with-game").is_some(), first("picks").is_some()).map_err(|e| e.to_string())?;
        more(&catalog, &github.public_key())?;
        if first("own").is_some() {
            command.push(github.public_key().into());
        }
        command.extend(["--github".into(), github.base.clone().into(), "--catalog".into(), catalog.into()]);
    }
    for (_, what) in asked.iter().filter(|(w, _)| *w == "unzipped") {
        let (version, to) = what.split_once(' ').ok_or("unzipped <version> <folder>")?;
        unzip(&make_zip(version, &port()?, size, false), &places_root.join(to)).map_err(|e| e.to_string())?;
    }
    for (_, what) in asked.iter().filter(|(w, _)| *w == "release") {
        let (zip, to) = what.split_once(' ').ok_or("release <zip> <folder>")?;
        // Kept here, or beside the finished packages.
        let kept = project().join("local/downloads/ports").join(zip);
        let beside = finished().ok().into_iter().flat_map(|(all, _)| all).map(|p| p.zip.with_file_name(zip)).find(|p| p.is_file());
        let zip = if kept.is_file() { kept } else { beside.unwrap_or(kept) };
        let bytes = std::fs::read(&zip).map_err(|e| format!("{} isn't there, download it once from the port's releases: {e}", zip.display()))?;
        unzip(&bytes, &places_root.join(to)).map_err(|e| e.to_string())?;
    }
    for (_, what) in asked.iter().filter(|(w, _)| *w == "package") {
        let (id, to) = what.split_once(' ').ok_or("package <id> <folder>")?;
        let from = project().join("local/packages").join(id);
        link_all(&from, &places_root.join(to)).map_err(|e| format!("{}: {e}", from.display()))?;
        if ["sotc", "tlg"].contains(&id) {
            // This project's folder looks like a checkout of their own to these two, whose things they would
            // take for the player's. With this file beside them they are a release, as on a player's PC.
            std::fs::write(places_root.join(to).join(format!("{id}-release.txt")), "").map_err(|e| e.to_string())?;
        }
    }
    for (_, what) in asked.iter().filter(|(w, _)| *w == "made-up") {
        let (id, to) = what.split_once(' ').ok_or("made-up <id> <folder>")?;
        let port = launcher_core::catalog::load().into_iter().find(|p| p.id == id).ok_or("there is no such port")?;
        let rules = port.game_files.and_then(|g| g.rules).ok_or("that port has no rules of its own")?;
        let about = format!("{{ \"titleId\": \"{}\", \"contentVersion\": \"{}\" }}", rules.ids[0], rules.version);
        let program = [b"\x7fELF".to_vec(), vec![0; 500_000]].concat();
        let mut files = vec![("sce_sys/param.json".to_owned(), about.into_bytes())];
        files.extend(rules.programs.iter().map(|p| (p.clone(), program.clone())));
        files.extend(rules.folders.iter().map(|f| (format!("{f}/x.bin"), vec![1; 100_000])));
        if let Some(l) = rules.list {
            let all: Vec<u8> = files.iter().flat_map(|(n, _)| format!("$/{n}\0").into_bytes()).collect();
            files.push((l.file, all));
        }
        for (name, bytes) in files {
            let to = places_root.join(to).join(name);
            std::fs::create_dir_all(to.parent().unwrap()).and_then(|()| std::fs::write(&to, bytes)).map_err(|e| e.to_string())?;
        }
    }
    for (_, what) in asked.iter().filter(|(w, _)| *w == "write") {
        let (to, words) = what.split_once(" | ").unwrap_or((what, ""));
        let to = places_root.join(to);
        std::fs::create_dir_all(to.parent().unwrap()).and_then(|()| std::fs::write(&to, words.replace("\\n", "\n"))).map_err(|e| e.to_string())?;
    }
    for (how, what) in asked.iter().filter(|(w, _)| matches!(*w, "move" | "copy")) {
        let (from, to) = what.split_once(" | ").ok_or("move <from> | <to>")?;
        let (from, to) = (places_root.join(from), places_root.join(to));
        let folder = to.parent().ok_or("move <from> | <to>")?;
        let done = std::fs::create_dir_all(folder).and_then(|()| if *how == "move" { std::fs::rename(&from, &to) } else { std::fs::copy(&from, &to).map(|_| ()) });
        done.map_err(|e| format!("{}: {e}", from.display()))?;
    }
    for (_, what) in asked.iter().filter(|(w, _)| *w == "sample") {
        let (from, to) = what.split_once(" | ").ok_or("sample <name> | <place>")?;
        let from = project().join("local/samples").join(from);
        copy_all(&from, &places_root.join(to)).map_err(|e| format!("{}: {e}", from.display()))?;
    }
    if let Some(more) = first("args") {
        command.extend(more.split(' ').map(OsString::from));
    }
    if let Some(play) = first("play") {
        command.extend(["--with".into(), play.split(" | ").collect::<Vec<_>>().join("|").into()]);
    }
    Ok(command)
}

/// GitHub's last answer about the real ports, kept from a run that asked.
fn last_answer() -> PathBuf {
    project().join("local/downloads/github.toml")
}

/// Gives the launcher that answer as if it had asked just now. GitHub answers only 60 times an hour, and
/// the runs would use that up.
fn hand_over_answer(places: &Places) {
    let Ok(text) = std::fs::read_to_string(last_answer()) else { return };
    let now = jiff::Timestamp::now().as_second();
    let text: Vec<String> = text.lines().map(|l| if l.starts_with("asked = ") { format!("asked = {now}") } else { l.to_owned() }).collect();
    let to = places.own_cache.join("github.toml");
    _ = to.parent().map(std::fs::create_dir_all);
    _ = std::fs::write(to, text.join("\n"));
}

/// Takes the answer about one port away again, as if it had none just now.
fn not_out(places: &Places, repository: &str) -> std::io::Result<()> {
    let file = places.own_cache.join("github.toml");
    let (text, about) = (std::fs::read_to_string(&file)?, format!("[repositories.\"{repository}\""));
    let mut theirs = false;
    let mut left: Vec<&str> = Vec::new();
    for l in text.lines() {
        if l.starts_with("[repositories.") {
            theirs = l.starts_with(&about);
        }
        if !theirs {
            left.push(l);
        }
    }
    std::fs::write(file, format!("{}\n{about}]\nasked = {}\n", left.join("\n"), jiff::Timestamp::now().as_second()))
}

/// Keeps a real answer for the next runs.
fn keep_answer(places: &Places) {
    let from = places.own_cache.join("github.toml");
    if std::fs::read_to_string(&from).is_ok_and(|t| t.contains("\"SulphurS16/") && t.contains(".answer]")) {
        _ = last_answer().parent().map(std::fs::create_dir_all);
        _ = std::fs::copy(from, last_answer());
    }
}

/// What a player does with a download by hand.
fn unzip(zip: &[u8], to: &Path) -> std::io::Result<()> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(zip)).map_err(std::io::Error::other)?;
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(std::io::Error::other)?;
        let name = f.name().map_err(std::io::Error::other)?.replace('\\', "/");
        std::fs::create_dir_all(to.join(&name).parent().unwrap())?;
        std::io::copy(&mut f, &mut std::fs::File::create(to.join(&name))?)?;
    }
    Ok(())
}

/// Waits for the program this run started, and stops it (only it) when its time is over.
fn wait(child: &mut Child, longest: Duration) -> Option<i32> {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(s)) => return Some(s.code().unwrap_or(-1)),
            Ok(None) if start.elapsed() < longest => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                _ = child.kill();
                _ = child.wait();
                return None;
            }
        }
    }
}
