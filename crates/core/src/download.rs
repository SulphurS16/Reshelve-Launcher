//! Fetching a release's zip. It goes into a `.part` file, so a cut connection or a closed launcher
//! goes on where it stopped. Asked for in pieces, each piece a request of its own.

use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::files::beside;
use crate::github::Asset;
use crate::net::{Net, refused};
use crate::trouble::{Trouble, disk};

const PIECE: u64 = 16 << 20;
/// How often a download that breaks off is taken up again without getting any further.
const TRIES: u32 = 5;

/// How much of it is there already.
pub fn part_size(to: &Path) -> u64 {
    std::fs::metadata(beside(to, "part")).map(|m| m.len()).unwrap_or(0)
}

pub fn forget(to: &Path) {
    _ = std::fs::remove_file(beside(to, "part"));
    _ = std::fs::remove_file(to);
}

/// One way to a file, and what it has to be asked for as.
#[derive(Clone, Debug)]
pub struct Way {
    pub url: String,
    pub accept: Option<&'static str>,
}

/// Fetches the whole file to `to`. `progress` gets the bytes there so far.
pub fn fetch(net: &Net, asset: &Asset, to: &Path, cancel: &AtomicBool, progress: &mut dyn FnMut(u64)) -> Result<PathBuf, Trouble> {
    fetch_by(net, &asset.name, asset.size, &[Way { url: asset.url.clone(), accept: None }], to, cancel, progress)?;
    Ok(to.to_path_buf())
}

/// The same for a file there is more than one way to. When one breaks off, it goes on by the next.
pub fn fetch_by(net: &Net, name: &str, size: u64, ways: &[Way], to: &Path, cancel: &AtomicBool, progress: &mut dyn FnMut(u64)) -> Result<(), Trouble> {
    let part = beside(to, "part");
    std::fs::create_dir_all(to.parent().unwrap_or(to)).map_err(|e| disk("the download has no place", &e))?;
    let mut file = OpenOptions::new().create(true).read(true).write(true).truncate(false).open(&part).map_err(|e| disk("the download can't be written", &e))?;
    let mut done = file.seek(SeekFrom::End(0)).map_err(|e| disk("the download can't be read", &e))?;
    if done > size {
        file.set_len(0).map_err(|e| disk("the download can't be written", &e))?;
        done = 0;
    }
    if done > 0 {
        log::info!("{name} goes on at {done} of {size}");
    }
    let (mut ways, mut by) = (ways.to_vec(), 0);
    let Some(mut at) = ways.first().map(|w| w.url.clone()) else { return Err(Trouble::NoRelease) };
    let (mut tries, mut last) = (0, done);
    while done < size {
        match piece(net, name, size, &ways[by], &mut at, &mut file, &mut done, cancel, progress) {
            Ok(()) => tries = 0,
            // One way may be closed while another one is open.
            Err(t @ (Trouble::Busy(_) | Trouble::NoRelease)) if ways.len() > 1 => {
                log::info!("{name} doesn't come this way: {t:?}");
                ways.remove(by);
                by %= ways.len();
                at = ways[by].url.clone();
            }
            Err(Trouble::Offline) if tries < TRIES => {
                // As long as it gets further each time, it goes on for ever.
                tries = if done > last { 1 } else { tries + 1 };
                last = done;
                by = (by + 1) % ways.len();
                at = ways[by].url.clone();
                log::info!("{name} broke off at {done}, try {tries}");
                pause(Duration::from_millis(400 << tries), cancel)?;
            }
            Err(e) => return Err(e),
        }
    }
    file.sync_all().map_err(|e| disk("the download can't be written", &e))?;
    drop(file);
    std::fs::rename(&part, to).map_err(|e| disk("the download can't be renamed", &e))
}

fn pause(long: Duration, cancel: &AtomicBool) -> Result<(), Trouble> {
    for _ in 0..long.as_millis() / 50 {
        if cancel.load(Ordering::Relaxed) {
            return Err(Trouble::Cancelled);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

#[expect(clippy::too_many_arguments)]
fn piece(net: &Net, name: &str, size: u64, by: &Way, at: &mut String, file: &mut std::fs::File, done: &mut u64, cancel: &AtomicBool, progress: &mut dyn FnMut(u64)) -> Result<(), Trouble> {
    let last = (*done + PIECE).min(size) - 1;
    let range = format!("bytes={done}-{last}");
    let heads: Vec<(&str, &str)> = std::iter::once(("range", range.as_str())).chain(by.accept.map(|a| ("accept", a))).collect();
    let (mut answer, ended) = net.get(at, &heads)?;
    let code = answer.status().as_u16();
    let whole = match code {
        206 => {
            let said = answer.headers().get("content-range").and_then(|v| v.to_str().ok()).unwrap_or("").to_owned();
            if !said.starts_with(&format!("bytes {done}-")) || !said.ends_with(&format!("/{size}")) {
                log::error!("a piece of {name} isn't the one asked for ({said})");
                return Err(Trouble::BadDownload);
            }
            false
        }
        // Somebody on the way doesn't do pieces: the whole file comes, from its start.
        200 => {
            let long = answer.headers().get("content-length").and_then(|v| v.to_str().ok()?.parse::<u64>().ok());
            if long.is_some_and(|n| n != size) {
                log::warn!("something else came in place of {name}");
                return Err(Trouble::Offline);
            }
            file.set_len(0).and_then(|()| file.seek(SeekFrom::Start(0))).map_err(|e| disk("the download can't be written", &e))?;
            *done = 0;
            true
        }
        // The address GitHub sent us on to has run out: ask for a new one.
        401 | 403 if *at != by.url => return Err(Trouble::Offline),
        _ => return Err(refused(&answer)),
    };
    *at = ended;
    let most = if whole { size } else { last + 1 - *done };
    let mut body = answer.body_mut().with_config().limit(most + 1).reader();
    let (mut got, mut piece) = (0, vec![0; 64 << 10]);
    while got < most {
        if cancel.load(Ordering::Relaxed) {
            return Err(Trouble::Cancelled);
        }
        let want = piece.len().min((most - got) as usize);
        let n = body.read(&mut piece[..want]).map_err(|e| {
            log::warn!("the download broke off: {e}");
            Trouble::Offline
        })?;
        if n == 0 {
            return Err(Trouble::Offline);
        }
        file.write_all(&piece[..n]).map_err(|e| disk("the download can't be written", &e))?;
        got += n as u64;
        *done += n as u64;
        progress(*done);
    }
    Ok(())
}
