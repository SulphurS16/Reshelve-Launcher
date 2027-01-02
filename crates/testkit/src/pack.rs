//! A release of the launcher as a player gets it (docs/building.md): the zip with the program, its texts and all
//! licenses, the zip's signature and the notes for the release's page. The key they are signed with is made once
//! and stays in `local/keys`, which never goes into Git.

use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use ed25519_compact::KeyPair;
use launcher_core::branding::{ID, NAME, UPDATE_KEY, release_name, version};
use launcher_core::{find, own_update, package};
use sha2::{Digest, Sha256};
use zip::write::SimpleFileOptions;

type Done<T> = Result<T, String>;

fn read(path: &Path) -> Done<Vec<u8>> {
    std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))
}

fn text(path: &Path) -> Done<String> {
    String::from_utf8(read(path)?).map_err(|e| format!("{}: {e}", path.display()))
}

fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// The public half as `branding.toml` has it.
fn public(pair: &KeyPair) -> String {
    pair.pk.to_pem().lines().filter(|l| !l.starts_with("--")).collect()
}

/// Makes the key if there is none, and says its public half.
pub fn key(project: &Path) -> Done<String> {
    let at = project.join("local/keys/release.pem");
    if !at.is_file() {
        std::fs::create_dir_all(at.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(&at, KeyPair::generate().sk.to_pem()).map_err(|e| e.to_string())?;
    }
    Ok(public(&signer(&at)?))
}

fn signer(at: &Path) -> Done<KeyPair> {
    let sk = ed25519_compact::SecretKey::from_pem(&text(at)?).map_err(|e| format!("{}: {e}", at.display()))?;
    Ok(KeyPair { pk: sk.public_key(), sk })
}

/// What only a program with the driver of the scripted runs says. A short word of it can be gone from the finished
/// program, where comparing with it became comparing numbers.
pub const DRIVER: &str = "there is no step called";

/// What has no place in a release: names from its maker's PC, a line for each in a file that stays there, and what
/// only development has.
fn private(project: &Path) -> Vec<String> {
    let own = std::fs::read_to_string(project.join("scripts/private.txt")).unwrap_or_default();
    own.lines().map(str::trim).filter(|l| !l.is_empty()).chain([DRIVER]).map(str::to_owned).collect()
}

/// Makes the release in a folder. The names of what it made.
pub fn pack(project: &Path, to: &Path) -> Done<Vec<PathBuf>> {
    let v = version();
    let keys = signer(&project.join("local/keys/release.pem"))?;
    if public(&keys) != UPDATE_KEY {
        return Err("branding.toml has another key, so the launcher would refuse its own updates".into());
    }
    let program = read(&project.join("target/release").join(format!("launcher{}", std::env::consts::EXE_SUFFIX)))?;
    // A new Windows doesn't have it, and the program wouldn't start there.
    if program.windows(12).any(|w| w.eq_ignore_ascii_case(b"VCRUNTIME140")) {
        return Err("the program needs Microsoft's Visual C++ runtime, build it with that inside".into());
    }
    let changes = changes(&text(&project.join("CHANGELOG.md"))?, v)?;

    let docs = project.join("docs/release");
    let readme = text(&docs.join("README.txt"))?.replace("@VERSION@", v).replace("@PROGRAM@", &hash(&program));
    if !readme.starts_with(&format!("{NAME} {v}\n")) {
        return Err("README.txt doesn't begin with the name and the version".into());
    }
    // A player opens these in Notepad, on older systems too.
    let plain = |t: String| t.replace("\r\n", "\n").replace('\n', "\r\n").into_bytes();
    let registry = std::fs::read_dir(project.join("local/cargo-home/registry/src")).ok().and_then(|mut d| d.next()?.ok()).ok_or("there are no libraries in local/cargo-home")?.path();
    let library = |name: &str| -> Done<PathBuf> {
        let lock = text(&project.join("Cargo.lock"))?;
        let v = lock.split(&format!("name = \"{name}\"\nversion = \"")).nth(1).and_then(|r| r.split('"').next()).ok_or(format!("{name} isn't in Cargo.lock"))?;
        Ok(registry.join(format!("{name}-{v}")))
    };
    let sdl = library("sdl3-src")?.join("SDL");
    let mut files: Vec<(String, Vec<u8>)> = vec![
        (format!("{ID}{}", std::env::consts::EXE_SUFFIX), program),
        ("README.txt".into(), plain(readme)),
        ("LICENSE.txt".into(), plain(text(&project.join("LICENSE"))?)),
        ("THIRD_PARTY.md".into(), plain(text(&project.join("THIRD_PARTY.md"))?)),
        ("licenses/Inter.txt".into(), plain(text(&project.join("assets/fonts/Inter-LICENSE.txt"))?)),
        ("licenses/Phosphor.txt".into(), plain(text(&project.join("assets/fonts/Phosphor-LICENSE.txt"))?)),
        ("licenses/SDL.txt".into(), plain(text(&sdl.join("LICENSE.txt"))?)),
        ("licenses/hidapi.txt".into(), plain(text(&sdl.join("src/hidapi/LICENSE-bsd.txt"))?)),
        ("licenses/zstd.txt".into(), plain(text(&library("zstd-sys")?.join("zstd/LICENSE"))?)),
        ("licenses/libraries.txt".into(), plain(text(&to.join("libraries.txt"))?)),
    ];
    // The list an update goes by: what isn't on it is the player's.
    let mut names: Vec<String> = files.iter().map(|(n, _)| n.clone()).chain(["files.txt".into()]).collect();
    names.sort();
    files.push(("files.txt".into(), plain(names.join("\n") + "\n")));
    let secret: String = keys.sk.to_pem().lines().filter(|l| !l.starts_with("--")).collect();
    let private = private(project);
    for (name, bytes) in &files {
        if [secret.as_bytes(), &keys.sk.seed()[..]].iter().any(|s| bytes.windows(s.len()).any(|x| x == *s)) {
            return Err(format!("{name} has the secret half of the key in it"));
        }
        for p in &private {
            // Windows has its texts in two bytes for each letter.
            let wide: Vec<u8> = p.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let found = |w: &[u8]| bytes.windows(w.len()).position(|x| x.eq_ignore_ascii_case(w));
            if let Some(at) = found(p.as_bytes()).or_else(|| found(&wide)) {
                let near = String::from_utf8_lossy(&bytes[at.saturating_sub(40)..(at + 100).min(bytes.len())]).into_owned();
                return Err(format!("{name} has {p:?} in it, which mustn't go out: {near:?}"));
            }
        }
    }

    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let how = SimpleFileOptions::default().compression_level(Some(9));
    for (name, bytes) in &files {
        z.start_file(name.as_str(), how).and_then(|()| z.write_all(bytes).map_err(Into::into)).map_err(|e| format!("{name}: {e}"))?;
    }
    let zip = z.finish().map_err(|e| e.to_string())?.into_inner();
    let signature = keys.sk.sign(&zip, None);
    // What it has and what is known of it is said once, on the front page.
    let front = text(&docs.join("README.md"))?;
    let notes = text(&docs.join("notes.md"))?.replace("@VERSION@", v).replace("@CHANGES@", &changes).replace("@ZIP@", &hash(&zip));
    let notes = notes.replace("@FEATURES@", &points(&front, "Features")?).replace("@KNOWN@", &points(&front, "Known issues")?);
    let name = format!("{}-{v}", release_name());
    let made = [(format!("{name}.zip"), zip), (format!("{name}.zip.sig"), signature.to_vec()), (format!("{name}-notes.md"), notes.into_bytes())];
    let mut out = Vec::new();
    for (name, bytes) in made {
        let at = to.join(name);
        std::fs::write(&at, bytes).map_err(|e| format!("{}: {e}", at.display()))?;
        out.push(at);
    }
    taken(&out[0], signature.as_ref())?;
    Ok(out)
}

/// Takes the finished zip the way the launcher takes a next version of its own.
fn taken(zip: &Path, signature: &[u8]) -> Done<()> {
    let port = own_update::itself(UPDATE_KEY).ok_or("the launcher has no key")?;
    let release = port.here().ok_or("there is no release for this system")?;
    let key = release.public_key.as_deref().and_then(package::key).ok_or("the key can't be read")?;
    let (go_on, to) = (AtomicBool::new(false), zip.with_extension("try"));
    _ = std::fs::remove_dir_all(&to);
    let done = package::genuine(zip, Some((&key, signature)), None, &go_on, &mut |_| {}).and_then(|()| package::unpack(zip, &to, release, &go_on, &mut |_, _| {}));
    let found = done.map_err(|t| format!("the launcher wouldn't take it: {t}")).map(|_| find::look(&port, &to));
    _ = std::fs::remove_dir_all(&to);
    match found? {
        Some(i) if i.version.to_string() == version() => Ok(()),
        _ => Err("the launcher doesn't know it once it is unpacked".into()),
    }
}

/// The list in one part of the front page.
fn points(page: &str, part: &str) -> Done<String> {
    let all: Vec<&str> = page.split("\n## ").find_map(|p| p.strip_prefix(part)).unwrap_or("").lines().filter(|l| l.starts_with("- ")).collect();
    if all.is_empty() { Err(format!("the front page has no list under {part}")) } else { Ok(all.join("\n")) }
}

/// What changed, from the changelog: the version's own part, or what isn't released yet.
fn changes(log: &str, version: &str) -> Done<String> {
    let part = |name: &str| log.split("\n## ").find(|p| p.split_whitespace().next() == Some(name)).and_then(|p| p.split_once('\n')).map(|(_, t)| t.trim().to_owned());
    part(version).or_else(|| part("Unreleased")).filter(|t| !t.is_empty()).ok_or_else(|| "CHANGELOG.md says nothing about this version".into())
}
