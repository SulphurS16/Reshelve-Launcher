//! Where everything is: the launcher's own folders, the player's folders, and the folders the ports
//! keep their things in. Every part of the launcher takes its paths from here, so a test run moves
//! all of them into one folder at once and can't reach the player's real ones.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Names of the folders inside a test folder, in the order of the fields below.
pub const STAMP_NAMES: [&str; 10] = ["home", "roaming", "local", "documents", "saved-games", "downloads", "desktop", "start-menu", "pictures", "videos"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Places {
    /// Set in a test run: the one folder everything below lives in.
    pub test_root: Option<PathBuf>,
    /// The launcher's settings, the library, play time.
    pub own_config: PathBuf,
    /// The launcher's downloads, backups, pictures, remembered answers, log.
    pub own_cache: PathBuf,
    pub home: PathBuf,
    /// Where programs keep settings that follow the player (`%APPDATA%`).
    pub roaming: PathBuf,
    /// Where programs keep caches and logs (`%LOCALAPPDATA%`).
    pub local: PathBuf,
    pub documents: PathBuf,
    pub saved_games: PathBuf,
    pub downloads: PathBuf,
    pub desktop: PathBuf,
    pub start_menu: PathBuf,
    /// Steam's own folder, where there is one.
    pub steam: Option<PathBuf>,
    /// Where screenshots usually land.
    pub pictures: PathBuf,
    pub videos: PathBuf,
    /// The top folders of the drives searched for ports installed by hand.
    pub drives: Vec<PathBuf>,
}

impl Places {
    /// The player's real folders. `id` names the launcher's own folder in them.
    pub fn real(id: &str) -> Places {
        let k = crate::known_folders();
        Places {
            test_root: None,
            own_config: k.roaming.join(id),
            own_cache: k.local.join(id),
            home: k.home,
            roaming: k.roaming,
            local: k.local,
            documents: k.documents,
            saved_games: k.saved_games,
            downloads: k.downloads,
            desktop: k.desktop,
            start_menu: k.start_menu,
            steam: crate::steam_folder(),
            pictures: k.pictures,
            videos: k.videos,
            drives: crate::drives(),
        }
    }

    /// The real folders, with the launcher's own things beside its program (`portable.txt`).
    /// A short word for the launcher's own folders, the same for every launcher that uses them.
    pub fn key(&self) -> String {
        let path = crate::plain(&self.own_config);
        let sum = path.to_string_lossy().bytes().fold(0xcbf2_9ce4_8422_2325_u64, |sum, b| (sum ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
        format!("{sum:016x}")
    }

    pub fn portable(id: &str, program_folder: &Path) -> Places {
        let data = program_folder.join("data");
        Places { own_config: data.clone(), own_cache: data.join("cache"), ..Places::real(id) }
    }

    /// A test run: every folder inside `root`.
    pub fn test(id: &str, root: &Path) -> Places {
        let [home, roaming, local, documents, saved_games, downloads, desktop, start_menu, pictures, videos] = STAMP_NAMES.map(|n| root.join(n));
        Places {
            test_root: Some(root.to_path_buf()),
            own_config: roaming.join(id),
            own_cache: local.join(id),
            drives: vec![root.join("drive")],
            home,
            roaming,
            local,
            documents,
            saved_games,
            downloads,
            desktop,
            start_menu,
            steam: Some(root.join("steam")).filter(|p| p.is_dir()),
            pictures,
            videos,
        }
    }

    /// Makes the folders a test run expects to find. The real ones exist already.
    pub fn prepare_test(&self) -> std::io::Result<()> {
        if self.test_root.is_some() {
            for p in [&self.home, &self.roaming, &self.local, &self.documents, &self.saved_games, &self.downloads, &self.desktop, &self.start_menu, &self.pictures, &self.videos] {
                std::fs::create_dir_all(p)?;
            }
            for d in &self.drives {
                std::fs::create_dir_all(d)?;
            }
        }
        Ok(())
    }

    /// Where a new port goes unless the player chose another folder.
    pub fn default_library(&self) -> PathBuf {
        self.home.join("Games")
    }

    /// The folders on this PC that a cloud takes along, as far as they are where those programs put them.
    pub fn clouds(&self) -> Vec<PathBuf> {
        let named = ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"].iter().filter(|_| self.test_root.is_none()).filter_map(std::env::var_os).map(PathBuf::from);
        let usual = ["OneDrive", "Dropbox", "Google Drive", "iCloudDrive", "Nextcloud"].iter().map(|n| self.home.join(n));
        let mut all: Vec<PathBuf> = named.chain(usual).filter(|p| p.is_dir()).collect();
        all.dedup();
        all
    }

    /// The environment a port is started with in a test run, so it keeps its things in the test
    /// folder too. Nothing in a real run.
    pub fn for_started_programs(&self) -> Vec<(OsString, OsString)> {
        if self.test_root.is_none() {
            return Vec::new();
        }
        let pairs: [(&str, &Path); 5] = [
            ("USERPROFILE", &self.home),
            ("HOME", &self.home),
            ("APPDATA", &self.roaming),
            ("LOCALAPPDATA", &self.local),
            ("XDG_CONFIG_HOME", &self.roaming),
        ];
        pairs.iter().map(|(k, v)| (OsString::from(k), v.as_os_str().to_owned())).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_run_never_points_outside_its_folder() {
        let root = Path::new("C:/runs/one");
        let p = Places::test("Name", root);
        let Places { test_root: _, own_config, own_cache, home, roaming, local, documents, saved_games, downloads, desktop, start_menu, steam: _, pictures, videos, drives } = &p;
        for path in [own_config, own_cache, home, roaming, local, documents, saved_games, downloads, desktop, start_menu, pictures, videos].into_iter().chain(drives) {
            assert!(path.starts_with(root), "{}", path.display());
        }
        assert!(p.default_library().starts_with(root));
        assert!(p.for_started_programs().iter().all(|(_, v)| Path::new(v).starts_with(root)));
        assert!(Places::real("Name").for_started_programs().is_empty());
    }
}
