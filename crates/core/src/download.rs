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

/// Fetches the whole file to `to`. `progress` gets the bytes there so far.
pub fn fetch(net: &Net, asset: &Asset, to: &Path, cancel: &AtomicBool, progress: &mut dyn FnMut(u64)) -> Result<PathBuf, Trouble> {
    let part = beside(to, "part");
    std::fs::create_dir_all(to.parent().unwrap_or(to)).map_err(|e| disk("the download has no place", &e))?;
    let mut file = OpenOptions::new().create(true).read(true).write(true).truncate(false).open(&part).map_err(|e| disk("the download can't be written", &e))?;
    let mut done = file.seek(SeekFrom::End(0)).map_err(|e| disk("the download can't be read", &e))?;
    if done > asset.size {
        file.set_len(0).map_err(|e| disk("the download can't be written", &e))?;
        done = 0;
    }
    if done > 0 {
        log::info!("{} goes on at {done} of {}", asset.name, asset.size);
    }
    let mut at = asset.url.clone();
    let (mut tries, mut last) = (0, done);
    while done < asset.size {
        match piece(net, asset, &mut at, &mut file, &mut done, cancel, progress) {
            Ok(()) => tries = 0,
            Err(Trouble::Offline) if tries < TRIES => {
                // As long as it gets further each time, it goes on for ever.
                tries = if done > last { 1 } else { tries + 1 };
                last = done;
                at = asset.url.clone();
                log::info!("{} broke off at {done}, try {tries}", asset.name);
                pause(Duration::from_millis(400 << tries), cancel)?;
            }
            Err(e) => return Err(e),
        }
    }
    file.sync_all().map_err(|e| disk("the download can't be written", &e))?;
    drop(file);
    std::fs::rename(&part, to).map_err(|e| disk("the download can't be renamed", &e))?;
    Ok(to.to_path_buf())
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

fn piece(net: &Net, asset: &Asset, at: &mut String, file: &mut std::fs::File, done: &mut u64, cancel: &AtomicBool, progress: &mut dyn FnMut(u64)) -> Result<(), Trouble> {
    let last = (*done + PIECE).min(asset.size) - 1;
    let (mut answer, ended) = net.get(at, &[("range", &format!("bytes={done}-{last}"))])?;
    let code = answer.status().as_u16();
    let whole = match code {
        206 => {
            let said = answer.headers().get("content-range").and_then(|v| v.to_str().ok()).unwrap_or("").to_owned();
            if !said.starts_with(&format!("bytes {done}-")) || !said.ends_with(&format!("/{}", asset.size)) {
                log::error!("a piece of {} isn't the one asked for ({said})", asset.name);
                return Err(Trouble::BadDownload);
            }
            false
        }
        // Somebody on the way doesn't do pieces: the whole file comes, from its start.
        200 => {
            file.set_len(0).and_then(|()| file.seek(SeekFrom::Start(0))).map_err(|e| disk("the download can't be written", &e))?;
            *done = 0;
            true
        }
        // The address GitHub sent us on to has run out: ask for a new one.
        401 | 403 if *at != asset.url => return Err(Trouble::Offline),
        _ => return Err(refused(&answer)),
    };
    *at = ended;
    let most = if whole { asset.size } else { last + 1 - *done };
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
