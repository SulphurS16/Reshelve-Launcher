//! A downloaded zip: whether it is what the port's maker signed, whether every name in it is one
//! that may be written, and unpacking it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{Read, Seek, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use ed25519_compact::{PublicKey, Signature};
use sha2::{Digest, Sha256};
use zip::ZipArchive;

use crate::catalog::Release;
use crate::trouble::{Trouble, disk};
use crate::version::{Version, from_pattern};

/// More than any port needs. Beyond it a zip is refused before anything is unpacked.
const MOST_BYTES: u64 = 8 << 30;
const MOST_FILES: usize = 20_000;

/// Reads a key written as in `-----BEGIN PUBLIC KEY-----`, without those lines.
pub fn key(text: &str) -> Option<PublicKey> {
    PublicKey::from_pem(&format!("-----BEGIN PUBLIC KEY-----\n{text}\n-----END PUBLIC KEY-----\n")).ok()
}

/// Checks a file against the signature its maker gave, and against GitHub's own check of it.
pub fn genuine(zip: &Path, signed: Option<(&PublicKey, &[u8])>, digest: Option<&str>, cancel: &AtomicBool, progress: &mut dyn FnMut(u64)) -> Result<(), Trouble> {
    if signed.is_none() && digest.is_none() {
        log::error!("there is nothing to check the download against");
        return Err(Trouble::NotGenuine);
    }
    let mut state = match signed {
        Some((key, signature)) => {
            let s = Signature::from_slice(signature).map_err(|_| Trouble::NotGenuine)?;
            Some(key.verify_incremental(&s).map_err(|_| Trouble::NotGenuine)?)
        }
        None => None,
    };
    let mut sum = Sha256::new();
    let mut file = File::open(zip).map_err(|e| disk("the download can't be read", &e))?;
    let mut piece = vec![0; 1 << 20];
    let mut done = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(Trouble::Cancelled);
        }
        let n = file.read(&mut piece).map_err(|e| disk("the download can't be read", &e))?;
        if n == 0 {
            break;
        }
        if let Some(s) = &mut state {
            s.absorb(&piece[..n]);
        }
        sum.update(&piece[..n]);
        done += n as u64;
        progress(done);
    }
    let found: String = sum.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if let Some(wanted) = digest.map(|d| d.strip_prefix("sha256:").unwrap_or(d))
        && !wanted.eq_ignore_ascii_case(&found)
    {
        log::error!("the download's SHA-256 is {found}, GitHub says {wanted}");
        return Err(Trouble::BadDownload);
    }
    if let Some(s) = state {
        s.verify().map_err(|_| {
            log::error!("the signature doesn't fit the download");
            Trouble::NotGenuine
        })?;
    }
    Ok(())
}

/// What a zip holds, checked and ready to be unpacked.
pub struct Contents {
    /// Place in the zip, name with `/` between folders, size.
    pub files: Vec<(usize, String, u64)>,
    pub bytes: u64,
}

impl Contents {
    pub fn names(&self) -> Vec<String> {
        self.files.iter().map(|(_, n, _)| n.clone()).collect()
    }
}

/// Reads a zip's list of contents and refuses it whole for one name that may not be written.
pub fn contents<R: Read + Seek>(zip: &mut ZipArchive<R>, release: &Release) -> Result<Contents, String> {
    if zip.len() > MOST_FILES {
        return Err(format!("it holds {} files", zip.len()));
    }
    let (mut files, mut bytes) = (Vec::new(), 0u64);
    let mut seen: BTreeMap<String, bool> = BTreeMap::new();
    let mut folders = BTreeSet::new();
    for i in 0..zip.len() {
        let f = zip.by_index_raw(i).map_err(|e| e.to_string())?;
        let raw = std::str::from_utf8(f.name_raw()).map_err(|_| "a name isn't readable".to_owned())?.to_owned();
        let (folder, name) = safe_name(&raw)?;
        let folder = folder || f.is_dir();
        if f.encrypted() || f.is_symlink() || (!folder && !f.is_file()) {
            return Err(format!("{raw:?} isn't an ordinary file"));
        }
        let low = name.to_lowercase();
        for (n, _) in low.match_indices('/') {
            folders.insert(low[..n].to_owned());
        }
        if folder {
            folders.insert(low);
            continue;
        }
        if seen.insert(low, true).is_some() {
            return Err(format!("{raw:?} is in it twice"));
        }
        if belongs(&release.players, &name) || belongs(&release.leave, &name) {
            return Err(format!("{raw:?} is the player's"));
        }
        if name.split('/').next().is_some_and(|f| f.eq_ignore_ascii_case(crate::swap::FOLDER)) {
            return Err(format!("{raw:?} is the launcher's"));
        }
        bytes = bytes.checked_add(f.size()).filter(|b| *b <= MOST_BYTES).ok_or("it unpacks to too much")?;
        files.push((i, name, f.size()));
    }
    if let Some(f) = folders.iter().find(|f| seen.contains_key(*f)) {
        return Err(format!("{f:?} is a file and a folder"));
    }
    if let Some(r) = release.required.iter().find(|r| !files.iter().any(|(_, n, _)| n == *r)) {
        return Err(format!("{r} isn't in it"));
    }
    Ok(Contents { files, bytes })
}

/// A name out of a zip as the launcher would write it, or why it won't. Both kinds of slash count:
/// some ports' zips are made on Windows with backslashes. Also says whether it names a folder.
pub(crate) fn safe_name(raw: &str) -> Result<(bool, String), String> {
    let name = raw.replace('\\', "/");
    let (folder, name) = match name.strip_suffix('/') {
        Some(n) => (true, n.to_owned()),
        None => (false, name),
    };
    let bad = |why: &str| Err(format!("{raw:?} {why}"));
    if name.len() > 200 {
        return bad("is too long");
    }
    for part in name.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return bad("leads out of the folder");
        }
        if part.chars().any(|c| c.is_control() || "<>:\"|?*".contains(c)) {
            return bad("has a character that may not be in a name");
        }
        if part.ends_with(['.', ' ']) || part.starts_with(' ') {
            return bad("ends in a dot or a space");
        }
        let stem = part.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
        let numbered = |p: &str| stem.strip_prefix(p).is_some_and(|n| n.chars().count() == 1 && n.chars().all(|c| "123456789\u{b9}\u{b2}\u{b3}".contains(c)));
        if ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str()) || numbered("COM") || numbered("LPT") {
            return bad("is a device");
        }
    }
    Ok((folder, name))
}

/// Whether a name is one of a list from the catalog: `name`, `folder/`, or with `*` for anything.
pub fn belongs(list: &[String], name: &str) -> bool {
    let name = name.to_lowercase();
    list.iter().any(|p| {
        let p = p.to_lowercase();
        match p.strip_suffix('/') {
            Some(folder) => name == folder || name.starts_with(&p),
            // A pattern without a folder in it counts for everything below what it names.
            None => fits(&p, &name) || name.match_indices('/').any(|(i, _)| fits(&p, &name[..i])),
        }
    })
}

/// `*` stands for any letters except a slash.
pub fn fits(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == name,
        Some((before, after)) => name.strip_prefix(before).is_some_and(|rest| (0..=rest.len()).filter(|i| rest.is_char_boundary(*i) && !rest[..*i].contains('/')).any(|i| fits(after, &rest[i..]))),
    }
}

/// Unpacks a zip that passed its checks into an empty folder. Every file's own check is made.
pub fn unpack(zip: &Path, to: &Path, release: &Release, cancel: &AtomicBool, progress: &mut dyn FnMut(u64, u64)) -> Result<Contents, Trouble> {
    let broken = |e: String| {
        log::error!("the zip is refused: {e}");
        Trouble::BadDownload
    };
    let file = File::open(zip).map_err(|e| disk("the download can't be read", &e))?;
    let mut zip = ZipArchive::new(std::io::BufReader::new(file)).map_err(|e| broken(e.to_string()))?;
    let contents = contents(&mut zip, release).map_err(broken)?;
    let mut done = 0;
    let mut piece = vec![0; 256 << 10];
    for (i, name, size) in &contents.files {
        let path = to.join(name);
        let write = |e: std::io::Error| disk(&format!("{name} can't be written"), &e);
        std::fs::create_dir_all(path.parent().unwrap_or(to)).map_err(write)?;
        let mut from = zip.by_index(*i).map_err(|e| broken(e.to_string()))?;
        let mut out = File::create_new(&path).map_err(write)?;
        let mut here = 0;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(Trouble::Cancelled);
            }
            let n = from.read(&mut piece).map_err(|e| broken(format!("{name}: {e}")))?;
            if n == 0 {
                break;
            }
            here += n as u64;
            if here > *size {
                return Err(broken(format!("{name} is longer than it says")));
            }
            out.write_all(&piece[..n]).map_err(write)?;
            done += n as u64;
            progress(done, contents.bytes);
        }
        if here != *size {
            return Err(broken(format!("{name} is shorter than it says")));
        }
        out.sync_all().map_err(write)?;
    }
    Ok(contents)
}

/// The version a folder of a port says it is, from the line its catalog entry names.
pub fn version_in(folder: &Path, release: &Release) -> Option<Version> {
    let mut start = Vec::new();
    File::open(folder.join(&release.version_file)).ok()?.take(4096).read_to_end(&mut start).ok()?;
    let text = String::from_utf8_lossy(&start);
    let line = text.trim_start_matches('\u{feff}').lines().next()?;
    std::iter::once(&release.version_line).chain(&release.version_lines_before).find_map(|l| from_pattern(l, line, false))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release() -> Release {
        toml::from_str(
            r#"tag = "v{version}"
            zip = "T-{version}.zip"
            program = "t.exe"
            version_file = "README.txt"
            version_line = "T {version}"
            required = ["t.exe"]
            own = ["t.exe", "README.txt"]
            players = ["portable.txt", "user/", "up/mine.dll"]
            leave = [".t-*"]"#,
        )
        .unwrap()
    }

    fn zip_of(names: &[&str]) -> ZipArchive<std::io::Cursor<Vec<u8>>> {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for n in names {
            w.start_file(*n, zip::write::SimpleFileOptions::default()).unwrap();
            w.write_all(b"x").unwrap();
        }
        ZipArchive::new(w.finish().unwrap()).unwrap()
    }

    #[test]
    fn names_that_may_not_be_written_are_refused() {
        for good in ["a.txt", r"up\b.dll", "a/b/c", "über.txt", "com.txt", "console.log", "a b.txt"] {
            assert!(safe_name(good).is_ok(), "{good}");
        }
        assert_eq!(safe_name(r"up\b.dll").unwrap(), (false, "up/b.dll".to_owned()));
        for bad in [
            "", "/a", r"\a", "..", "../a", r"a\..\b", "a/../../b", "./a", "a//b", "C:/a", r"C:\a", "a:stream", "a.", "a ", "a/ b", "nul", "NUL.txt", "com1", "Com9.dll", "lpt\u{b2}.x", "a\u{0}b", "a\nb", "a?b", "a*", "a|b",
            "CONIN$",
        ] {
            assert!(safe_name(bad).is_err(), "{bad:?}");
        }
        assert!(safe_name(&"x/".repeat(120)).is_err());
    }

    #[test]
    fn a_zip_is_taken_whole_or_not_at_all() {
        let r = release();
        let names = |n: &[&str]| contents(&mut zip_of(n), &r).map(|c| c.names());
        assert_eq!(names(&["t.exe", r"up\a.dll"]).unwrap(), ["t.exe", "up/a.dll"]);
        for bad in [
            &["README.txt"][..],
            &["t.exe", "../x"],
            &["t.exe", "T.EXE"],
            &["t.exe", "a", "a/b"],
            &["t.exe", "portable.txt"],
            &["t.exe", "User/settings.txt"],
            &["t.exe", r"UP\Mine.dll"],
            &["t.exe", ".t-old/x"],
            &["t.exe", ".launcher/journal.toml"],
        ] {
            assert!(names(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn patterns_fit_what_they_name() {
        let l = |p: &[&str]| p.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
        assert!(belongs(&l(&["a/*.dll"]), "A/b.DLL") && !belongs(&l(&["a/*.dll"]), "a/b/c.dll"));
        assert!(belongs(&l(&[".t-*"]), ".t-old/deep/x") && !belongs(&l(&[".t-*"]), "x/.t-old"));
        assert!(belongs(&l(&["user/"]), "user/x") && belongs(&l(&["user/"]), "user") && !belongs(&l(&["user/"]), "users/x"));
    }
}
