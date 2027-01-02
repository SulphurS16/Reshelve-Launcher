//! A port for tests: a program that does nothing a player could see. It stays for as many seconds as
//! `stay.txt` beside it says, and ends with the code `end.txt` says. Before that it writes what
//! `does.txt` says into its player folder, as a game writes its settings, a line `file | words // more words`
//! for each, and how it was started into `started.txt` there.
//!
//! Each time it runs as a game it leaves a log in a folder named by the time, whose last line says that it ended. With
//! `crash.txt` beside it, it breaks off without that, as a game does that its graphics driver ends.
//!
//! It answers what the real ones answer: `--this-pc` writes what this PC can do, `--prepared` says whether
//! its shaders are made, which they are unless `unprepared.txt` is beside it, and `--prepare` makes them.
//! That file holds how many are made already. With `crash-at.txt` it breaks off once at that number.
//!
//! While `no-dlss.txt` is beside it, its graphics card can't be opened with DLSS: with that chosen it ends in it
//! once and notes that, as the real ones do. `stuck.txt` keeps `--prepare` from ending when it is asked to.
//!
//! With `picks.txt` beside it, it picks its first settings as it starts where there are none, and a start that did so
//! ends after a second, as a real one's does. With `asked` in that file it also writes them when it is asked to, by
//! `--first-settings`. Without it that ends with 2, as with every word it doesn't know.
//!
//! `--check-game <folder>` looks for `game.txt` there or in a folder in it, and for the update's `update.txt` beside
//! that. Without a folder it is the one its settings name, and the update's they name. `--whole` takes two seconds and
//! finds `damaged.txt`.

use std::io::Read as _;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How many shaders there are.
const ALL: u32 = 50;

fn main() {
    let folder = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)).unwrap_or_default();
    let number = |name: &str| std::fs::read_to_string(folder.join(name)).ok().and_then(|t| t.trim().parse::<f64>().ok()).unwrap_or(0.0);
    let own = |name: &str| std::env::var_os(name).map(|a| PathBuf::from(a).join("Testport")).unwrap_or_else(|| folder.clone());
    let (player, cache) = (own("APPDATA"), own("LOCALAPPDATA"));
    _ = std::fs::create_dir_all(&player);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let asked = |a: &str| args.iter().any(|x| x == a);
    let left = folder.join("unprepared.txt");
    if asked("--check-game") {
        let settings = std::fs::read_to_string(player.join("settings.txt")).unwrap_or_default();
        let set = |name: &str| settings.lines().filter_map(|l| l.split_once('=')).find(|(k, _)| k.trim() == name).map(|(_, v)| v.trim()).filter(|v| !v.is_empty()).map(PathBuf::from);
        let given = args.iter().skip_while(|a| *a != "--check-game").nth(1).filter(|a| !a.starts_with("--")).map(PathBuf::from);
        let update = if given.is_some() { None } else { set("update_folder") };
        // Asked about the folder around the game's it means the game's, and about its settings only what they say.
        let below = |f: &PathBuf| std::fs::read_dir(f).into_iter().flatten().flatten().map(|e| e.path()).find(|p| p.join("game.txt").is_file());
        let meant = given.map(|f| if f.join("game.txt").is_file() { f } else { below(&f).unwrap_or(f) });
        let game = meant.or_else(|| set("game_folder")).unwrap_or_default();
        if asked("--whole") {
            std::thread::sleep(Duration::from_secs(2));
        }
        let wrong = if !game.join("game.txt").is_file() {
            "The game isn't in this folder."
        } else if !game.join("update.txt").is_file() && !update.is_some_and(|u| u.join("update.txt").is_file()) {
            "Update 1.03 is missing. Put it in the game's folder or beside it."
        } else if asked("--whole") && game.join("damaged.txt").is_file() {
            "data.bin is damaged."
        } else {
            return;
        };
        println!("{wrong}");
        std::process::exit(5);
    }
    if asked("--this-pc") {
        _ = std::fs::create_dir_all(&cache);
        _ = std::fs::write(cache.join("this-pc.txt"), "dlss = file\nfsr = on\nxess = off\nrays = off\nreflex = on\nantilag = off\ncard = Test Card\n");
        return;
    }
    let (trial, lacks) = (cache.join("trial-dlss.txt"), cache.join("lacks-dlss.txt"));
    if (asked("--prepared") || asked("--prepare")) && std::fs::read_to_string(player.join("settings.txt")).is_ok_and(|t| t.contains("upscaling = dlss")) && !lacks.is_file() {
        _ = std::fs::create_dir_all(&cache);
        if trial.is_file() {
            _ = std::fs::rename(&trial, &lacks);
        } else if folder.join("no-dlss.txt").is_file() {
            _ = std::fs::write(&trial, "1");
            std::process::exit(0xC000_0005_u32 as i32);
        }
    }
    if asked("--prepared") {
        println!("{}", if left.is_file() { format!("{} {ALL}", number("unprepared.txt")) } else { "ready".into() });
        return;
    }
    if asked("--prepare") {
        // Closing its input stops it, as with the real ones.
        let stop = Arc::new(AtomicBool::new(false));
        if folder.join("stuck.txt").is_file() {
            _ = std::fs::create_dir_all(&cache);
            _ = std::fs::write(cache.join("trial-shader.txt"), "1");
            println!("1 {ALL}");
            std::thread::sleep(Duration::from_secs(60));
        }
        let s = stop.clone();
        std::thread::spawn(move || {
            _ = std::io::stdin().read_to_end(&mut Vec::new());
            s.store(true, Ordering::Relaxed);
        });
        for n in number("unprepared.txt") as u32..=ALL {
            if stop.load(Ordering::Relaxed) {
                return;
            }
            println!("{n} {ALL}");
            _ = std::fs::write(&left, n.to_string());
            if n > 0 && number("crash-at.txt") as u32 == n {
                _ = std::fs::remove_file(folder.join("crash-at.txt"));
                std::process::exit(3);
            }
            std::thread::sleep(Duration::from_millis(90));
        }
        _ = std::fs::remove_file(&left);
        println!("ready");
        return;
    }
    let settings = player.join("settings.txt");
    if asked("--first-settings") {
        if !std::fs::read_to_string(folder.join("picks.txt")).is_ok_and(|t| t.trim() == "asked") {
            std::process::exit(2);
        }
        if !settings.is_file() {
            _ = std::fs::write(&settings, "upscaling = fsr\nbloom = 0\n");
        }
        println!("Test Card (a card of its own), upscaled");
        return;
    }
    if folder.join("picks.txt").is_file() && !settings.is_file() {
        _ = std::fs::create_dir_all(&cache);
        _ = std::fs::write(cache.join("running.txt"), "1");
        std::thread::sleep(Duration::from_millis(300));
        _ = std::fs::write(&settings, "upscaling = fsr\nbloom = 0\n");
        std::thread::sleep(Duration::from_secs(1));
        std::process::exit(0xC000_0409_u32 as i32);
    }
    _ = std::fs::write(player.join("started.txt"), format!("with [{}] quiet {}", args.join(" "), std::env::var("TESTPORT_QUIET").unwrap_or_default()));
    let log = cache.join("logs").join(jiff::Timestamp::now().strftime("%Y%m%d-%H%M%S").to_string()).join("port.log");
    _ = log.parent().map(std::fs::create_dir_all);
    _ = std::fs::write(&log, "it runs\nand does somethi");
    std::thread::sleep(Duration::from_secs_f64(number("stay.txt").clamp(0.0, 600.0)));
    if folder.join("crash.txt").is_file() {
        std::process::abort();
    }
    _ = std::fs::write(&log, "it runs\nit ended\n");
    for line in std::fs::read_to_string(folder.join("does.txt")).unwrap_or_default().lines() {
        if let Some((file, words)) = line.split_once(" | ") {
            let to = player.join(file);
            _ = to.parent().map(std::fs::create_dir_all);
            _ = std::fs::write(to, words.replace(" // ", "\n"));
        }
    }
    std::process::exit(number("end.txt") as i32);
}
