//! Ports the player has already, unzipped by hand, found where they are. Nothing is moved.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use launcher_platform::Places;

use crate::catalog::{Port, Release};
use crate::library::{Installed, Origin};
use crate::package::{belongs, safe_name, version_in};
use crate::swap::Swap;

/// How far down it looks, and for how long at most.
const DEPTH: usize = 4;
const LONGEST: Duration = Duration::from_secs(20);

/// Folders that hold no ports and a great many files.
const SKIP: [&str; 16] = [
    "appdata", "windows", "program files", "program files (x86)", "programdata", "$recycle.bin", "system volume information", "node_modules", "steamapps", "onedrivetemp", "perflogs", "recovery", "msocache", "library",
    "proc", "sys",
];

/// What a folder is as an installed port, if it is one.
pub fn look(port: &Port, folder: &Path) -> Option<Installed> {
    let release = port.here()?;
    if !folder.join(&release.program).is_file() {
        return None;
    }
    let version = version_in(folder, release)?;
    // What the launcher itself put there says best which files are the port's.
    let files = match Swap::in_folder(folder).now().filter(|s| s.version == version) {
        Some(s) => s.files,
        None => own_files(folder, release),
    };
    Some(Installed { folder: folder.to_path_buf(), version, origin: Origin::Found, files })
}

/// The port's own files in a folder, as the release's own list has them, or by every name its releases have
/// had where there is no such list.
fn own_files(folder: &Path, release: &Release) -> Vec<String> {
    let list = release.list.as_ref().and_then(|l| std::fs::read_to_string(folder.join(l)).ok());
    if let Some(l) = list {
        let mut found: Vec<String> = l.lines().map(|n| n.trim().trim_start_matches('\u{feff}').replace('\\', "/")).filter(|n| safe_name(n).is_ok_and(|(folder, _)| !folder) && !belongs(&release.players, n) && folder.join(n).is_file()).collect();
        found.sort();
        found.dedup();
        return found;
    }
    let mut found = Vec::new();
    let mut open = vec![(folder.to_path_buf(), String::new(), 0)];
    while let Some((at, name, depth)) = open.pop() {
        for e in std::fs::read_dir(&at).into_iter().flatten().flatten() {
            let Ok(kind) = e.file_type() else { continue };
            let name = format!("{name}{}", e.file_name().to_string_lossy());
            if kind.is_file() && belongs(&release.own, &name) && !belongs(&release.players, &name) {
                found.push(name);
            } else if kind.is_dir() && depth < 3 && release.own.iter().any(|o| o.to_lowercase().starts_with(&format!("{}/", name.to_lowercase()))) {
                open.push((e.path(), format!("{name}/"), depth + 1));
            }
        }
    }
    found.sort();
    found
}

/// Whether somebody works on a program here. The copies in there are for trying out, and nothing of them is a
/// player's.
fn worked_on(folder: &Path) -> bool {
    folder.join(".git").exists()
}

/// Looks for these ports in the places a player unzips things to, and where they have started programs
/// from. `library` is the launcher's own folder for ports. Of several copies it is the newest version, as many
/// unzip the next one beside the one before.
pub fn search(ports: &[&Port], places: &Places, library: &Path) -> Vec<(String, Installed)> {
    let start = Instant::now();
    let mut found: Vec<(String, Installed)> = Vec::new();
    let mut take = |folder: &Path| {
        for p in ports {
            let Some(i) = look(p, folder) else { continue };
            log::info!("{} {} found", p.port, i.version);
            match found.iter_mut().find(|(id, _)| *id == p.id) {
                Some((_, before)) if i.version > before.version => *before = i,
                Some(_) => {}
                None => found.push((p.id.clone(), i)),
            }
        }
    };
    if places.test_root.is_none() {
        // Started right out of its zip, a program is in there and soon gone again.
        let passing = launcher_platform::plain(&std::env::temp_dir());
        let programs: Vec<String> = ports.iter().filter_map(|p| Some(p.here()?.program.to_lowercase())).collect();
        for p in launcher_platform::started_programs() {
            if p.file_name().is_some_and(|n| programs.contains(&n.to_string_lossy().to_lowercase()))
                && let Some(folder) = p.parent()
                && !launcher_platform::plain(folder).starts_with(&passing)
                && !folder.ancestors().any(worked_on)
            {
                take(folder);
            }
        }
    }
    let mut roots = vec![library.to_path_buf(), places.downloads.clone(), places.desktop.clone(), places.documents.clone(), places.home.clone()];
    for d in &places.drives {
        roots.extend(["Games", "Ports", "Emulation", "Game"].map(|n| d.join(n)));
    }
    let mut seen: HashSet<PathBuf> = HashSet::new();
    let mut open: VecDeque<(PathBuf, usize)> = roots.into_iter().map(|r| (r, 0)).collect();
    while let Some((folder, depth)) = open.pop_front() {
        if start.elapsed() > LONGEST {
            log::info!("looking for ports took too long and stopped");
            break;
        }
        // The first folders are looked into whatever they are: the player may have pointed at one.
        if !seen.insert(launcher_platform::plain(&folder)) || depth > 0 && worked_on(&folder) {
            continue;
        }
        take(&folder);
        if depth == DEPTH {
            continue;
        }
        for e in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            // Links are left alone: they can lead round in circles.
            if e.file_type().is_ok_and(|t| t.is_dir()) && !name.starts_with('.') && !SKIP.contains(&name.as_str()) {
                open.push_back((e.path(), depth + 1));
            }
        }
    }
    log::info!("looked into {} folders in {} ms", seen.len(), start.elapsed().as_millis());
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The newest of several copies counts, and none somebody works on.
    #[test]
    fn the_newest_copy_is_found() {
        let root = std::env::temp_dir().join(format!("launcher-find-{}", std::process::id()));
        _ = std::fs::remove_dir_all(&root);
        let ports = crate::catalog::load();
        let port = ports.iter().find(|p| p.id == "sotc").unwrap();
        let line = port.here().unwrap().version_line.clone();
        for (at, version) in [("a/one", "0.2.0"), ("b", "0.10.0"), ("c", "0.9.0"), ("d/checkout/dist", "0.11.0")] {
            let folder = root.join(at);
            std::fs::create_dir_all(&folder).unwrap();
            for f in &port.here().unwrap().required {
                std::fs::write(folder.join(f), "x").unwrap();
            }
            std::fs::write(folder.join("README.txt"), line.replace("{version}", version)).unwrap();
        }
        std::fs::create_dir_all(root.join("d/checkout/.git")).unwrap();
        let places = Places { test_root: Some(root.clone()), ..Places::test("nowhere", &root.join("nowhere")) };
        let found = search(&[port], &places, &root);
        assert_eq!(found.iter().map(|(id, i)| (id.as_str(), i.version.to_string(), i.folder.clone())).collect::<Vec<_>>(), [("sotc", "0.10.0".to_owned(), root.join("b"))]);
        _ = std::fs::remove_dir_all(&root);
    }

    /// What is found on the PC it runs on. Only reads.
    #[test]
    #[ignore = "looks at the real folders of this PC"]
    fn the_real_places_are_searched() {
        let ports = crate::catalog::load();
        let places = Places::real("Reshelve");
        for (id, i) in search(&ports.iter().collect::<Vec<_>>(), &places, &places.home.join("Games")) {
            println!("{id} {} in {}", i.version, i.folder.display());
        }
        for p in launcher_platform::started_programs().iter().filter(|p| ports.iter().any(|x| p.ends_with(&x.here().unwrap().program))) {
            println!("started once: {}", p.display());
        }
    }
}
