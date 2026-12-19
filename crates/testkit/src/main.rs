//! Runs scripts through the real launcher, each in a folder of its own under `local/runs`.
//!
//! ```text
//! launcher-test run scripts/runs/library.run [more.run ...] [--release] [--keep-going]
//! ```
//!
//! A run's folder holds `places` (everything the launcher thinks is the player's PC), `shots` (the
//! pictures), `run.log` (each step) and `launcher.log`. A run that hangs is stopped after its time.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode};
use std::time::{Duration, Instant};

use launcher_core::branding::ID;
use launcher_core::platform::Places;

/// Longest time for one script, unless it says `#! minutes 20`.
const MINUTES: u64 = 3;

fn project() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).ancestors().nth(2).unwrap().to_path_buf()
}

fn main() -> ExitCode {
    let all: Vec<String> = std::env::args().skip(1).collect();
    let release = all.iter().any(|a| a == "--release");
    let keep_going = all.iter().any(|a| a == "--keep-going");
    let scripts: Vec<&String> = all.iter().skip(1).filter(|a| !a.starts_with("--")).collect();
    if all.first().map(String::as_str) != Some("run") || scripts.is_empty() {
        eprintln!("launcher-test run <script> [<script> ...] [--release] [--keep-going]");
        return ExitCode::from(2);
    }
    let program = project().join("target").join(if release { "release" } else { "debug" }).join(format!("launcher{}", std::env::consts::EXE_SUFFIX));
    if !program.is_file() {
        eprintln!("build the launcher first: {} isn't there", program.display());
        return ExitCode::from(2);
    }
    let mut failed = 0;
    for s in scripts {
        match run(&program, Path::new(s)) {
            Ok(folder) => println!("ok      {s}   {}", folder.display()),
            Err(e) => {
                println!("FAILED  {s}   {e}");
                failed += 1;
                if !keep_going {
                    break;
                }
            }
        }
    }
    ExitCode::from(u8::from(failed > 0))
}

fn run(program: &Path, script: &Path) -> Result<PathBuf, String> {
    let text = std::fs::read_to_string(script).map_err(|e| format!("{}: {e}", script.display()))?;
    let minutes = text.lines().find_map(|l| l.strip_prefix("#! minutes ")?.trim().parse().ok()).unwrap_or(MINUTES);
    let name = script.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let stamp = jiff::ZonedDateTime::now().strftime("%Y%m%d-%H%M%S");
    let folder = project().join("local/runs").join(format!("{stamp}-{name}"));
    let places_root = folder.join("places");
    let places = Places::test(ID, &places_root);
    places.prepare_test().map_err(|e| e.to_string())?;

    let mut child = Command::new(program)
        .arg("--test")
        .arg(&places_root)
        .arg("--script")
        .arg(script)
        .arg("--out")
        .arg(&folder)
        .spawn()
        .map_err(|e| format!("it could not be started: {e}"))?;
    let ended = wait(&mut child, Duration::from_secs(60 * minutes));
    _ = std::fs::copy(launcher_core::log::path(&places), folder.join("launcher.log"));
    match ended {
        Some(0) => Ok(folder),
        Some(code) => Err(format!("ended with {code}, see {}", folder.display())),
        None => Err(format!("stopped after {minutes} minutes, see {}", folder.display())),
    }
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
