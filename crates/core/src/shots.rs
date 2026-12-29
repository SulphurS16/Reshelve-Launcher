//! The player's own screenshots of a game: those a port takes itself, and those the player's other programs
//! take, which are where Windows, the graphics card's overlay and ShareX put them. One of these is of this
//! game when the game or the port is in its name or its folder's, or when it was taken while the game ran.
//! They are only looked at, and only the folders such programs use.

use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use launcher_platform::Places;

use crate::catalog::Port;
use crate::times::Session;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shot {
    pub path: PathBuf,
    /// When it was taken, in seconds since 1970.
    pub at: i64,
}

/// More than anybody looks through here. The folder has the rest.
const MOST: usize = 60;
/// Pictures taken as the game closes still count.
const AFTER: i64 = 5;

/// Letters and digits only, so `Demon's Souls` and `demon_souls` can be compared.
fn bare(name: &str) -> String {
    name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// The newest first.
pub fn find(port: &Port, folder: &Path, player: &Path, places: &Places, sessions: &[Session]) -> Vec<Shot> {
    let names: Vec<String> = [&port.game, &port.port].into_iter().chain(&port.also_called).map(|n| bare(n)).filter(|n| n.len() > 3).collect();
    // Some programs name their folders after the one the game is in.
    let own = folder.file_name().map(|n| bare(&n.to_string_lossy())).unwrap_or_default();
    let of_this = |name: &str| {
        let name = bare(name);
        names.iter().any(|n| name.contains(n)) || (name == own && own.len() > 3)
    };
    let mut all: Vec<Shot> = Vec::new();
    let mut look = |folder: &Path, named: bool| {
        for e in std::fs::read_dir(folder).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_file())) {
            let path = e.path();
            let picture = path.extension().is_some_and(|x| ["png", "jpg", "jpeg"].iter().any(|p| x.eq_ignore_ascii_case(p)));
            let taken = e.metadata().ok().and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64);
            let (true, Some(at)) = (picture, taken) else { continue };
            if named || of_this(&e.file_name().to_string_lossy()) || sessions.iter().any(|s| (s.start..=s.end() + AFTER).contains(&at)) {
                all.push(Shot { path, at });
            }
        }
    };
    let below = |f: &Path| -> Vec<(PathBuf, bool)> {
        let folders = std::fs::read_dir(f).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir()));
        folders.map(|e| (e.path(), of_this(&e.file_name().to_string_lossy()))).collect()
    };
    // The port's own folder for them, where some have one for each day or save.
    if let Some(own) = port.keeps().and_then(|k| k.screenshots.as_ref()).map(|s| player.join(s)) {
        look(&own, true);
        for (f, _) in below(&own) {
            look(&f, true);
        }
    }
    // Pictures from many games lie side by side here, some of them in a folder for each month or game.
    for f in [places.pictures.join("Screenshots"), places.videos.join("Captures"), places.videos.join("NVIDIA"), places.videos.join("Radeon ReLive"), places.documents.join("ShareX").join("Screenshots")] {
        look(&f, false);
        for (f, named) in below(&f) {
            look(&f, named);
        }
    }
    // Here are the player's own things, so only a folder with the game's name counts.
    for f in [&places.pictures, &places.videos] {
        for (f, _) in below(f).into_iter().filter(|(_, named)| *named) {
            look(&f, true);
        }
    }
    all.sort_by(|a, b| b.at.cmp(&a.at).then_with(|| b.path.cmp(&a.path)));
    all.dedup_by(|a, b| a.path == b.path);
    all.truncate(MOST);
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_pictures_of_this_game_are_taken() {
        let root = std::env::temp_dir().join(format!("launcher-shots-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&root);
        let places = Places::test("Name", &root);
        let port = crate::catalog::load().into_iter().find(|p| p.id == "regaliant").unwrap();
        let put = |path: PathBuf, at: i64| {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, b"x").unwrap();
            let f = std::fs::File::options().write(true).open(&path).unwrap();
            f.set_modified(UNIX_EPOCH + std::time::Duration::from_secs(at as u64)).unwrap();
        };
        let name = |s: &Shot| s.path.file_name().unwrap().to_string_lossy().into_owned();
        let shots = places.pictures.join("Screenshots");
        put(shots.join("Screenshot (1).png"), 1000);
        put(shots.join("Screenshot (2).png"), 1500);
        put(shots.join("Screenshot (3).png"), 2004);
        put(shots.join("notes.txt"), 1500);
        put(shots.join("Screenshot (4).png"), 9000);
        put(places.videos.join("Captures/Demon's Souls 2026-12-01.png"), 8000);
        put(places.videos.join("NVIDIA/Regaliant-0.1.0/Shot.PNG"), 7000);
        put(places.videos.join("NVIDIA/Port here/Shot of it.jpg"), 6000);
        put(places.videos.join("NVIDIA/Elden Ring/Shot.png"), 7000);
        put(places.documents.join("ShareX/Screenshots/2026-12/a.jpg"), 1200);
        put(places.pictures.join("Holiday/beach.png"), 1500);
        put(places.pictures.join("Demon Souls/castle.png"), 10);
        let found = find(&port, &root.join("Port here"), &root.join("player"), &places, &[Session { start: 1200, seconds: 800 }]);
        assert_eq!(found.iter().map(name).collect::<Vec<_>>(), ["Demon's Souls 2026-12-01.png", "Shot.PNG", "Shot of it.jpg", "Screenshot (3).png", "Screenshot (2).png", "a.jpg", "castle.png"]);
        assert_eq!(found[0].at, 8000);
        // A port that takes its own has them in its player folder.
        let port = crate::catalog::load().into_iter().find(|p| p.id == "sotc").unwrap();
        put(root.join("player/screenshots/one.png"), 50);
        put(root.join("player/other/two.png"), 50);
        assert_eq!(find(&port, &root.join("x"), &root.join("player"), &places, &[]).iter().map(name).collect::<Vec<_>>(), ["one.png"]);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
