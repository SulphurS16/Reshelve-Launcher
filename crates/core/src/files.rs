//! Reading and writing the launcher's own small files.

use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

/// Writes a file in one step: beside it first, then in its place. Nobody ever reads half of it, and a
/// failure leaves the old one as it was.
pub fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    std::fs::create_dir_all(folder)?;
    let beside = beside(path, "new");
    let write = || {
        let mut f = std::fs::File::create(&beside)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&beside, path)
    };
    write().inspect_err(|_| _ = std::fs::remove_file(&beside))
}

/// A name in the same folder with a word added, such as `settings.toml.new`.
pub fn beside(path: &Path, word: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_owned();
    name.push(".");
    name.push(word);
    path.with_file_name(name)
}

/// Reads one of the launcher's own files. A missing one is the default. A broken one is kept beside
/// as `.broken` and the default is used, so a bad file never stops the launcher.
pub fn read_own<T: serde::de::DeserializeOwned + Default>(path: &Path) -> T {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return T::default(),
        Err(e) => {
            log::warn!("{} could not be read: {e}", path.display());
            String::from("=")
        }
    };
    toml::from_str(&text).unwrap_or_else(|e| {
        log::warn!("{} is broken and set aside: {}", path.display(), e.message());
        _ = std::fs::rename(path, beside(path, "broken"));
        T::default()
    })
}

pub fn write_own<T: serde::Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let text = toml::to_string_pretty(value).map_err(io::Error::other)?;
    write_whole(path, text.as_bytes()).inspect_err(|e| log::error!("{} could not be written: {e}", path.display()))
}

/// Every file in a folder and the folders in it, by its name from there with `/` between folders.
pub fn below(folder: &Path) -> Vec<(String, PathBuf)> {
    fn walk(folder: &Path, name: &str, deep: u32, all: &mut Vec<(String, PathBuf)>) {
        for e in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let name = format!("{name}{}", e.file_name().to_string_lossy());
            match e.file_type() {
                Ok(t) if t.is_dir() && deep > 0 => walk(&e.path(), &format!("{name}/"), deep - 1, all),
                Ok(t) if t.is_file() => all.push((name, e.path())),
                _ => {}
            }
        }
    }
    let mut all = Vec::new();
    walk(folder, "", 12, &mut all);
    all.sort();
    all
}

/// The size of everything in a folder.
pub fn size_of(folder: &Path) -> u64 {
    let Ok(dir) = std::fs::read_dir(folder) else { return 0 };
    dir.flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => size_of(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map(|m| m.len()).unwrap_or(0),
            _ => 0,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_broken_file_is_set_aside() {
        let dir = std::env::temp_dir().join(format!("launcher-files-{}", std::process::id()));
        let path = dir.join("a").join("settings.toml");
        assert_eq!(read_own::<Vec<(String, String)>>(&path).len(), 0);
        write_whole(&path, b"not = [toml").unwrap();
        #[derive(serde::Deserialize, serde::Serialize, Default, PartialEq, Debug)]
        struct T {
            n: u32,
        }
        assert_eq!(read_own::<T>(&path), T { n: 0 });
        assert!(beside(&path, "broken").is_file() && !path.exists());
        write_own(&path, &T { n: 3 }).unwrap();
        write_own(&path, &T { n: 4 }).unwrap();
        assert_eq!(read_own::<T>(&path), T { n: 4 });
        assert!(!beside(&path, "new").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
