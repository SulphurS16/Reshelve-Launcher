//! NVIDIA's files for DLSS. They are NVIDIA's software under NVIDIA's own license, so no port may bring
//! them along: they are fetched from NVIDIA's repository on GitHub once the player accepts that license.
//! What comes has to be exactly these files.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use crate::catalog::{Dlss, Port};
use crate::github::Asset;
use crate::install::Where;
use crate::net::Net;
use crate::trouble::{Trouble, disk};
use crate::{download, package};

pub const LICENSE: &str = "https://github.com/NVIDIA/DLSS/blob/v310.9.16/LICENSE.txt";

/// The release of NVIDIA's the ports were made with. Name, size and SHA-256 of each file.
const FROM: &str = "https://raw.githubusercontent.com/NVIDIA/DLSS/v310.9.16/lib/Windows_x86_64/rel/";
const FILES: [(&str, u64, &str); 2] = [
    ("nvngx_dlss.dll", 58_956_912, "d00b5b0ab29c3ca101b70c3a5ecb3a01b7ef33766a3383a28a18623083e6123e"),
    ("nvngx_dlssg.dll", 7_506_544, "8d59d49b36410dd6b62fef2503a5871d347415bd85d943fa0848563a95dd50c7"),
];

/// Where a port looks for them, in what the launcher may write.
pub fn folder(d: &Dlss, at: &Where) -> PathBuf {
    let fill = d.folder.replace("{player}", &at.player.to_string_lossy()).replace("{cache}", &at.cache.to_string_lossy());
    PathBuf::from(fill.replace('/', std::path::MAIN_SEPARATOR_STR))
}

/// Whether one of them is there, fetched or put into the port's folder by the player.
pub fn has(d: &Dlss, at: &Where, port_folder: &Path, name: &str) -> bool {
    folder(d, at).join(name).is_file() || port_folder.join(&d.beside).join(name).is_file()
}

/// Whether DLSS itself can be used, as far as NVIDIA's files go.
pub fn ready(d: &Dlss, at: &Where, port_folder: &Path) -> bool {
    d.files.first().is_some_and(|f| has(d, at, port_folder, f))
}

/// Fetches those that are missing. `far` gets the bytes there and the bytes in all.
pub fn fetch(net: &Net, port: &Port, at: &Where, port_folder: &Path, cancel: &AtomicBool, far: &dyn Fn(u64, u64)) -> Result<(), Trouble> {
    let d = port.dlss.as_ref().ok_or(Trouble::NotThere)?;
    let missing: Vec<&(&str, u64, &str)> = FILES.iter().filter(|(n, ..)| d.files.iter().any(|f| f == n) && !has(d, at, port_folder, n)).collect();
    let all: u64 = missing.iter().map(|(_, size, _)| size).sum();
    let to = folder(d, at);
    std::fs::create_dir_all(&to).map_err(|e| disk("NVIDIA's files have no place", &e))?;
    let free = launcher_platform::free_space(&to).map_err(|e| disk("the free space isn't known", &e))?;
    if free < all + (50 << 20) {
        return Err(Trouble::NoSpace(all + (50 << 20) - free));
    }
    let mut before = 0;
    for (name, size, sum) in missing {
        // Beside its name until it has passed its check, so the game never finds a part of it.
        let new = to.join(format!("{name}.download"));
        let asset = Asset { name: (*name).to_owned(), size: *size, url: net.place(&format!("{FROM}{name}")), digest: None };
        if !new.is_file() {
            download::fetch(net, &asset, &new, cancel, &mut |n| far(before + n, all))?;
        }
        package::genuine(&new, None, Some(sum), cancel, &mut |_| {}).inspect_err(|e| {
            if *e != Trouble::Cancelled {
                download::forget(&new);
            }
        })?;
        crate::swap::rename(&new, &to.join(name)).map_err(|e| disk("NVIDIA's file can't be put in place", &e))?;
        before += size;
        log::info!("{name} is there");
    }
    Ok(())
}
