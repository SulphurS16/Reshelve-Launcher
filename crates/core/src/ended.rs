//! How a game ended, written behind the last line of its log by the launcher, which outlives it. A game that its
//! graphics driver ends, or that somebody ends, has no last word there itself, and a report with that log says nothing
//! of it. The ports' own launchers do the same.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use crate::branding;

/// Windows writes down what it knows some seconds after the end.
const PATIENCE: Duration = Duration::from_secs(15);

/// Notes that the game with this number gave back `code`. `told`: the reason is known, so nobody else is asked. It takes
/// its time, and has a thread of its own.
pub fn note(log: &Path, process: u32, code: u32, told: bool) -> io::Result<()> {
    let until = Instant::now() + if told { Duration::ZERO } else { PATIENCE };
    let said = loop {
        let said = launcher_platform::failed(process);
        if !said.is_empty() || Instant::now() >= until {
            break said;
        }
        std::thread::sleep(Duration::from_millis(500));
    };
    for s in &said {
        log::info!("the system says {s}");
    }
    write(log, code, &said, told)
}

fn write(log: &Path, code: u32, said: &[String], told: bool) -> io::Result<()> {
    let by = format!("after its end, from {} {},", branding::NAME, branding::version());
    let mut text = format!("{by} the game gave back {code:#x}\n");
    said.iter().for_each(|s| text += &format!("{by} Windows says {s}\n"));
    if said.is_empty() && !told && cfg!(windows) {
        text += &format!("{by} Windows has written nothing down about it\n");
    }
    // The last line may have been cut off.
    let mut f = File::options().read(true).append(true).open(log)?;
    let mut last = [b'\n'];
    if f.seek(SeekFrom::End(-1)).is_ok() {
        f.read_exact(&mut last)?;
    }
    if last != [b'\n'] {
        text.insert(0, '\n');
    }
    f.write_all(text.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_end_goes_behind_the_last_line() {
        let log = std::env::temp_dir().join(format!("launcher-ended-{}.log", std::process::id()));
        std::fs::write(&log, "a line that was cut o").unwrap();
        write(&log, 0xc000_0005, &["it failed in driver64.dll 1.2 at 0x10, with 0xc0000005".to_owned()], false).unwrap();
        write(&log, 3, &[], true).unwrap();
        let text = std::fs::read_to_string(&log).unwrap();
        std::fs::remove_file(&log).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!((lines.len(), lines[0]), (4, "a line that was cut o"));
        assert!(lines[1].ends_with("the game gave back 0xc0000005") && lines[2].ends_with("Windows says it failed in driver64.dll 1.2 at 0x10, with 0xc0000005") && lines[3].ends_with("gave back 0x3"));
        assert!(lines[1].starts_with("after its end, from Reshelve Launcher "));
    }
}
