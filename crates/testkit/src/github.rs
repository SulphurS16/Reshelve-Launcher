//! A stand-in for GitHub on this PC, for what the real one can't be asked to do: releases that come
//! while the launcher watches, broken and false ones, a connection that breaks off.
//!
//! It serves one port, "Testport", made up here: a small program, a README with its version, and some
//! bytes to download. Its releases are signed with a key made for the run. It can serve the real ports'
//! finished packages too, from where they are on this PC (`Package`), before they are on GitHub.
//!
//! `GET /tell/<what>` changes it while it runs:
//! ```text
//! release 1.1.0        a new latest release
//! none                 no release at all
//! sound                everything as it should be again
//! false-signature      signed with another key
//! broken-zip           cut short before it was signed, so only the zip itself is bad
//! changed              one byte changed after signing
//! old-inside 1.0.0     the zip of an older version under the new name
//! bad-name             a name in the zip that leads out of the folder
//! cut 3000000          every answer breaks off after so many bytes, once for each piece
//! slow 2000000         so many bytes a second
//! limit                no more questions allowed, only files
//! gone                 nobody answers
//! own-dead             the launcher's own next version ends at once
//! own-dies             it begins to start and never comes up
//! ```

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Cursor, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ed25519_compact::KeyPair;
use launcher_core::branding::{ID, NAME, REPOSITORY, release_name};
use sha2::{Digest, Sha256};
use zip::write::SimpleFileOptions;

#[derive(Clone, Default)]
struct Faults {
    false_signature: bool,
    broken_zip: bool,
    changed: bool,
    old_inside: Option<String>,
    bad_name: bool,
    cut: Option<usize>,
    slow: Option<usize>,
    limit: bool,
    gone: bool,
    none: bool,
    /// GitHub's servers for files can't be reached, and something else answers in their place.
    no_files: bool,
    own_dead: bool,
    own_dies: bool,
}

/// A release that is finished and lies on this PC: its repository, the zip with its signature beside it,
/// and the text of its page.
#[derive(Clone)]
pub struct Package {
    pub repository: String,
    pub zip: PathBuf,
    pub page: PathBuf,
}

impl Package {
    fn name(&self) -> String {
        self.zip.file_name().unwrap_or_default().to_string_lossy().into_owned()
    }
}

/// A game that doesn't exist, for a library with many of them. It is the fake port under another name.
#[derive(Clone)]
pub struct MadeUp {
    pub id: String,
    pub game: String,
    /// What its port is called, and so its folders and its releases.
    pub port: String,
    /// It has a release. Without one it is still to come.
    pub out: bool,
}

/// So many of them.
pub fn made_up(count: usize, coming: &[&str]) -> Vec<MadeUp> {
    const NAMES: [&str; 20] = [
        "Cinder Orchard",
        "The Ninth Bell",
        "Glasswater",
        "Tin Cathedral",
        "Ravens of Aldmoor",
        "Deepwell Station",
        "Low Sun Rally",
        "Kestrel's Reach",
        "Northern Ferry",
        "Moth and Lantern",
        "Saltmarsh Road",
        "A Quiet Engine",
        "Skyharbor 9",
        "Amberhollow",
        "Wolves of the Veld",
        "Paper Harbor",
        "Ember and Oak",
        "Thornwick",
        "The Long Meridian",
        "Quarry of Echoes",
    ];
    let one = |i: usize| {
        let game = match i / NAMES.len() {
            0 => NAMES[i].to_owned(),
            again => format!("{} {}", NAMES[i % NAMES.len()], again + 1),
        };
        let id = game.to_lowercase().replace('\'', "").replace(' ', "-");
        MadeUp { out: !coming.contains(&id.as_str()), port: format!("{}-Port", game.replace(['\'', ' '], "")), id, game }
    };
    (0..count).map(one).collect()
}

impl MadeUp {
    pub fn program(&self) -> String {
        format!("{}{}", self.id, std::env::consts::EXE_SUFFIX)
    }

    /// Its entry in the catalog, out of the fake port's own. Its picture is one of those drawn for the designs of
    /// 2027-01-02, where they are on this PC, or the ground every port without a picture has.
    pub fn write_entry(&self, catalog: &Path, pictures: &Path, key: &str) -> std::io::Result<()> {
        let folder = catalog.join(&self.id);
        std::fs::create_dir_all(&folder)?;
        let picture = std::fs::copy(pictures.join(format!("{}.jpg", self.id)), folder.join("page.jpg")).is_ok();
        // Each ground in a colour of its own.
        let hue = self.id.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(u32::from(b)));
        let part = |by: u32, from: u32, span: u32| from + (hue >> by) % span;
        let colour = |from: u32, span: u32| format!("#{:02x}{:02x}{:02x}", part(3, from, span), part(9, from, span), part(15, from, span));
        let art = format!("{}ground = [\"{}\", \"{}\"]\nglow = \"{}\"\n", if picture { "picture = { file = \"page.jpg\", focus = [0.55, 0.6] }\n" } else { "" }, colour(20, 50), colour(5, 16), colour(90, 120));
        let (head, rest) = plain_entry(key).split_once("[art]\n").map(|(a, b)| (a.to_owned(), b.to_owned())).unwrap_or_default();
        let rest = &rest[rest.find("[release").unwrap_or(0)..];
        let text = format!("{head}[art]\n{art}{rest}").replace(&program_name(), &self.program()).replace("Test Game", &self.game).replace("Testport", &self.port);
        std::fs::write(folder.join("port.toml"), text)
    }

    /// What somebody has who unzipped it by hand.
    pub fn unzip(&self, version: &str, program: &[u8], to: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(to)?;
        std::fs::write(to.join(self.program()), program)?;
        std::fs::write(to.join("README.txt"), format!("{} {version} - a stand-in for a port\r\n", self.port))
    }
}

/// The fake port's entry without a game's files to look for.
fn plain_entry(key: &str) -> String {
    let entry = include_str!("testport.toml").replace("SYSTEM", launcher_core::platform::SYSTEM).replace("PROGRAM", &program_name()).replace("KEY", key);
    entry.replace("GAME-CHECK", "").replace("GAME-FILES", "").replace("SUITS", "")
}

/// A zip and its signature.
type Made = Arc<(Vec<u8>, Vec<u8>)>;

struct State {
    version: String,
    faults: Faults,
    /// Made once per version and fault, so a download that goes on finds the same bytes.
    made: BTreeMap<String, Made>,
    /// Where an answer was cut already, so going on from there works.
    cut_at: Vec<usize>,
    requests: u32,
}

pub struct Github {
    pub base: String,
    key: KeyPair,
    program: Vec<u8>,
    size: usize,
    packages: Vec<Package>,
    /// The folder with NVIDIA's own files.
    nvidia: Option<PathBuf>,
    /// The launcher's own next version, and its program.
    own: Option<(String, Vec<u8>)>,
    made_up: Vec<MadeUp>,
    /// Where it writes down what it is asked for.
    log: Mutex<std::fs::File>,
    state: Mutex<State>,
}

impl Github {
    /// Starts it. `program` is the fake port's program, `size` the bytes to download besides.
    #[expect(clippy::too_many_arguments)]
    pub fn start(version: &str, program: Vec<u8>, size: usize, packages: Vec<Package>, nvidia: Option<PathBuf>, own: Option<(String, Vec<u8>)>, made_up: Vec<MadeUp>, log: &Path) -> std::io::Result<Arc<Github>> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let g = Arc::new(Github {
            base: format!("http://{}", listener.local_addr()?),
            key: KeyPair::generate(),
            program,
            size,
            packages,
            nvidia,
            own,
            made_up,
            log: Mutex::new(std::fs::File::create(log)?),
            state: Mutex::new(State { version: version.to_owned(), faults: Faults::default(), made: BTreeMap::new(), cut_at: Vec::new(), requests: 0 }),
        });
        let me = g.clone();
        std::thread::spawn(move || {
            for s in listener.incoming().flatten() {
                let me = me.clone();
                std::thread::spawn(move || _ = me.serve(s));
            }
        });
        Ok(g)
    }

    /// The public half of the key its releases are signed with.
    pub fn public_key(&self) -> String {
        self.key.pk.to_pem().lines().filter(|l| !l.starts_with("--")).collect()
    }

    /// The launcher's own next version, its zip and the signature.
    fn own_release(&self, version: &str, program: &[u8], f: &Faults) -> Arc<(Vec<u8>, Vec<u8>)> {
        let id = format!("own {version} {} {}", f.own_dead, f.own_dies);
        if let Some(m) = self.state.lock().unwrap().made.get(&id) {
            return m.clone();
        }
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in own_files(version, if f.own_dead { &self.program } else { program }, f.own_dies) {
            z.start_file(name, SimpleFileOptions::default()).unwrap();
            z.write_all(&bytes).unwrap();
        }
        let zip = z.finish().unwrap().into_inner();
        let made = Arc::new((zip.clone(), self.key.sk.sign(&zip, None).to_vec()));
        self.state.lock().unwrap().made.insert(id, made.clone());
        made
    }

    /// The fake port's entry, as the launcher's catalog holds the real ones.
    pub fn write_catalog(&self, folder: &Path, with_game: bool, picks: bool) -> std::io::Result<()> {
        std::fs::create_dir_all(folder.join("testport"))?;
        std::fs::write(folder.join("ports.toml"), "ports = [\"testport\"]\n")?;
        let key = self.public_key();
        let entry = include_str!("testport.toml").replace("SYSTEM", launcher_core::platform::SYSTEM).replace("PROGRAM", &program_name()).replace("KEY", &key);
        // Most runs do without a game's files, so the fake port only wants some when it is told so.
        let (check, files) = if with_game {
            ("check = [\"--check-game\", \"{game}\"]\nwhole = \"--whole\"", "[game-files]\nsetting = \"game_folder\"\nupdate = \"update_folder\"\nversion = \"1.03\"")
        } else {
            ("", "")
        };
        // Such a port keeps the game's folder apart from its settings.
        let files = if picks { "[game-files]\nrecord = \"game.txt\"\nversion = \"1.03\"" } else { files };
        let suits = if picks { "suits = { writes = [\"--first-settings\"], by-start = true, leaves = [\"{cache}/running.txt\"] }" } else { "" };
        let entry = entry.replace("GAME-CHECK", check).replace("GAME-FILES", files).replace("SUITS", suits);
        std::fs::write(folder.join("testport/port.toml"), entry)
    }

    /// The zip and its signature for a version, with the faults asked for.
    fn release(&self, version: &str, f: &Faults) -> Arc<(Vec<u8>, Vec<u8>)> {
        let id = format!("{version} {} {} {} {:?} {}", f.false_signature, f.broken_zip, f.changed, f.old_inside, f.bad_name);
        if let Some(m) = self.state.lock().unwrap().made.get(&id) {
            return m.clone();
        }
        let inside = f.old_inside.as_deref().unwrap_or(version);
        let mut zip = make_zip(inside, &self.program, self.size, f.bad_name);
        if f.broken_zip {
            let half = zip.len() / 2;
            zip[half..half + 4096].fill(0);
        }
        let key = if f.false_signature { KeyPair::generate() } else { self.key.clone() };
        let signature = key.sk.sign(&zip, None).to_vec();
        if f.changed {
            let at = zip.len() / 3;
            zip[at] ^= 1;
        }
        let made = Arc::new((zip, signature));
        self.state.lock().unwrap().made.insert(id, made.clone());
        made
    }

    fn note(&self, what: &str) {
        _ = writeln!(self.log.lock().unwrap(), "{what}");
    }

    /// Does what `/tell/` asks for.
    pub fn tell(&self, what: &str) -> Result<(), String> {
        let (word, value) = what.split_once(' ').unwrap_or((what, ""));
        let number = || value.parse::<usize>().map_err(|_| format!("{what}: that isn't a number"));
        let mut s = self.state.lock().unwrap();
        match word {
            "release" => s.version = value.to_owned(),
            "none" => s.faults.none = true,
            "sound" => s.faults = Faults::default(),
            "false-signature" => s.faults.false_signature = true,
            "broken-zip" => s.faults.broken_zip = true,
            "changed" => s.faults.changed = true,
            "old-inside" => s.faults.old_inside = Some(value.to_owned()),
            "bad-name" => s.faults.bad_name = true,
            "cut" => s.faults.cut = Some(number()?),
            "slow" => s.faults.slow = Some(number()?),
            "limit" => s.faults.limit = true,
            "gone" => s.faults.gone = true,
            "no-files" => s.faults.no_files = true,
            "own-dead" => s.faults.own_dead = true,
            "own-dies" => s.faults.own_dies = true,
            _ => return Err(format!("{what}: no such thing")),
        }
        Ok(())
    }

    fn serve(&self, stream: TcpStream) -> std::io::Result<()> {
        let mut from = BufReader::new(stream.try_clone()?);
        let mut to = stream;
        loop {
            let mut line = String::new();
            if from.read_line(&mut line)? == 0 {
                return Ok(());
            }
            let path = line.split_whitespace().nth(1).unwrap_or("/").to_owned();
            let mut heads = BTreeMap::new();
            loop {
                let mut h = String::new();
                if from.read_line(&mut h)? == 0 || h.trim().is_empty() {
                    break;
                }
                if let Some((k, v)) = h.split_once(':') {
                    heads.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
                }
            }
            if let Some(what) = path.strip_prefix("/tell/") {
                let r = self.tell(&what.replace("%20", " "));
                let (code, text) = if let Err(e) = &r { ("400 Bad Request", e.as_str()) } else { ("200 OK", "done") };
                answer(&mut to, code, &[], text.as_bytes())?;
                return Ok(());
            }
            let (version, faults, n) = {
                let mut s = self.state.lock().unwrap();
                s.requests += 1;
                (s.version.clone(), s.faults.clone(), s.requests)
            };
            let range = heads.get("range").cloned();
            self.note(&format!("{n}: {path}{}", range.as_ref().map(|r| format!(" ({r})")).unwrap_or_default()));
            if faults.gone {
                return Ok(());
            }
            if path == "/repos/Test/Testport/releases/latest" {
                self.latest(&mut to, &version, &faults, heads.get("if-none-match"))?;
            } else if let Some((v, program)) = self.own.as_ref().filter(|_| path == format!("/repos/{REPOSITORY}/releases/latest") || path.contains(&format!("/{ID}-"))) {
                let made = self.own_release(v, program, &faults);
                let name = format!("{}-{v}.zip", release_name());
                if path.starts_with("/repos/") {
                    let body = format!(
                        r###"{{"tag_name":"v{v}","body":"## Changes\n- What is new in {v}\n- More of it","assets":[{{"name":"{name}","size":{},"browser_download_url":"{base}/dl/{name}"}},{{"name":"{name}.sig","size":64,"browser_download_url":"{base}/dl/{name}.sig"}}]}}"###,
                        made.0.len(),
                        base = self.base,
                    );
                    answer(&mut to, "200 OK", &[("content-type", "application/json")], body.as_bytes())?;
                } else if !self.file(&mut to, if path.ends_with(".sig") { &made.1 } else { &made.0 }, range.as_deref(), &faults)? {
                    return Ok(());
                }
            } else if let Some(p) = self.packages.iter().find(|p| path == format!("/repos/{}/releases/latest", p.repository)) {
                self.package(&mut to, p, &faults)?;
            } else if let Some((i, m)) = self.made_up.iter().enumerate().find(|(_, m)| m.out && path == format!("/repos/Test/{}/releases/latest", m.port)) {
                let body = format!(
                    r###"{{"tag_name":"v1.0.0","published_at":"2026-12-{:02}T10:00:00Z","body":"## Changes\n- {} runs at every frame rate.","assets":[{{"name":"{port}-1.0.0.zip","size":3000000,"browser_download_url":"{base}/dl/{port}-1.0.0.zip"}},{{"name":"{port}-1.0.0.zip.sig","size":64,"browser_download_url":"{base}/dl/{port}-1.0.0.zip.sig"}}]}}"###,
                    1 + i % 28,
                    m.game,
                    port = m.port,
                    base = self.base,
                );
                answer(&mut to, "200 OK", &[("content-type", "application/json")], body.as_bytes())?;
            } else if path.starts_with("/NVIDIA/") && faults.no_files {
                // The line's owner sends a page of its own instead.
                answer(&mut to, "200 OK", &[], b"<html>Not here</html>")?;
            } else if let Some(name) = path.strip_prefix("/NVIDIA/").or(path.strip_prefix("/repos/NVIDIA/")).and_then(|p| p.split('?').next()?.rsplit('/').next()) {
                if path.starts_with("/repos/") && faults.limit {
                    answer(&mut to, "403 Forbidden", &[("x-ratelimit-remaining", "0")], b"{}")?;
                    continue;
                }
                if path.starts_with("/repos/") && !heads.get("accept").is_some_and(|a| a.contains("raw")) {
                    answer(&mut to, "200 OK", &[("content-type", "application/json")], b"{\"encoding\":\"none\"}")?;
                    continue;
                }
                match self.nvidia.as_ref().and_then(|f| std::fs::read(f.join(name)).ok()) {
                    Some(bytes) if !self.file(&mut to, &bytes, range.as_deref(), &faults)? => return Ok(()),
                    Some(_) => {}
                    None => answer(&mut to, "404 Not Found", &[], b"")?,
                }
            } else if let Some(name) = path.strip_prefix("/dl/") {
                // As GitHub does, the file itself is somewhere else.
                answer(&mut to, "302 Found", &[("location", &format!("{}/file/{name}?signed=1", self.base))], b"")?;
            } else if let Some(name) = path.strip_prefix("/file/").map(|p| p.split('?').next().unwrap_or(p)) {
                if let Some(p) = self.packages.iter().find(|p| p.name() == name.trim_end_matches(".sig")) {
                    let bytes = std::fs::read(p.zip.with_file_name(name))?;
                    if !self.file(&mut to, &bytes, range.as_deref(), &faults)? {
                        return Ok(());
                    }
                    continue;
                }
                let wanted = name.trim_start_matches("Testport-").trim_end_matches(".sig").trim_end_matches(".zip").to_owned();
                let made = self.release(&wanted, &faults);
                let bytes = if name.ends_with(".sig") { &made.1 } else { &made.0 };
                if !self.file(&mut to, bytes, range.as_deref(), &faults)? {
                    return Ok(());
                }
            } else {
                answer(&mut to, "404 Not Found", &[], b"{}")?;
            }
        }
    }

    fn latest(&self, to: &mut TcpStream, version: &str, f: &Faults, seen: Option<&String>) -> std::io::Result<()> {
        if f.limit {
            let later = (jiff::Timestamp::now().as_second() + 1800).to_string();
            return answer(to, "403 Forbidden", &[("x-ratelimit-remaining", "0"), ("x-ratelimit-reset", &later)], b"{}");
        }
        if f.none {
            return answer(to, "404 Not Found", &[], b"{}");
        }
        let made = self.release(version, f);
        let sum: String = Sha256::digest(&made.0).iter().map(|b| format!("{b:02x}")).collect();
        let etag = format!("\"{}\"", &sum[..16]);
        if seen == Some(&etag) {
            return answer(to, "304 Not Modified", &[("etag", &etag)], b"");
        }
        let name = format!("Testport-{version}.zip");
        let digest = if f.changed { String::new() } else { format!(",\"digest\":\"sha256:{sum}\"") };
        // With the parts of GitHub's own answer the launcher has no use for, so it meets them here too.
        let body = format!(
            r###"{{"url":"{base}/repos/Test/Testport/releases/1","html_url":"{base}/Test/Testport/releases/tag/v{version}","id":1,"author":{{"login":"Test","id":1}},"name":"Testport {version}","target_commitish":"main","tag_name":"v{version}","draft":false,"prerelease":false,"published_at":"2026-12-19T10:00:00Z","body":"Testport {version}\r\n\r\n## Changes\r\n- What is new in {version}. It took a while.\r\n- Something else\r\n  that goes on (issue #3).\r\n\r\n## Requirements\r\n- None","assets":[{{"url":"{base}/repos/Test/Testport/releases/assets/1","id":1,"label":null,"content_type":"application/zip","state":"uploaded","download_count":3,"name":"{name}","size":{},"browser_download_url":"{base}/dl/{name}"{digest}}},{{"url":"{base}/repos/Test/Testport/releases/assets/2","id":2,"state":"uploaded","digest":null,"name":"{name}.sig","size":{},"browser_download_url":"{base}/dl/{name}.sig"}}]}}"###,
            made.0.len(),
            made.1.len(),
            base = self.base,
        );
        answer(to, "200 OK", &[("etag", &etag), ("content-type", "application/json")], body.as_bytes())
    }

    /// GitHub's answer about a package, as if it were published.
    fn package(&self, to: &mut TcpStream, p: &Package, f: &Faults) -> std::io::Result<()> {
        let (zip, signature) = (std::fs::read(&p.zip)?, std::fs::metadata(p.zip.with_extension("zip.sig"))?.len());
        let sum: String = Sha256::digest(&zip).iter().map(|b| format!("{b:02x}")).collect();
        let name = p.name();
        let version = name.trim_end_matches(".zip").rsplit('-').next().unwrap_or_default();
        let page: String = std::fs::read_to_string(&p.page)?.chars().flat_map(|c| match c {
            '"' => vec!['\\', '"'],
            '\\' => vec!['\\', '\\'],
            '\n' => vec!['\\', 'n'],
            '\r' => vec![],
            '\t' => vec![' '],
            c => vec![c],
        }).collect();
        if f.limit || f.none {
            return answer(to, "404 Not Found", &[], b"{}");
        }
        let body = format!(
            r###"{{"id":1,"name":"{version}","tag_name":"v{version}","draft":false,"prerelease":false,"published_at":"2026-12-29T10:00:00Z","body":"{page}","assets":[{{"name":"{name}","state":"uploaded","size":{},"browser_download_url":"{base}/dl/{name}","digest":"sha256:{sum}"}},{{"name":"{name}.sig","state":"uploaded","size":{signature},"browser_download_url":"{base}/dl/{name}.sig"}}]}}"###,
            zip.len(),
            base = self.base,
        );
        answer(to, "200 OK", &[("etag", &format!("\"{}\"", &sum[..16])), ("content-type", "application/json")], body.as_bytes())
    }

    /// Sends a file or a piece of it. False when the connection was broken off on purpose.
    fn file(&self, to: &mut TcpStream, bytes: &[u8], range: Option<&str>, f: &Faults) -> std::io::Result<bool> {
        let whole = bytes.len();
        let span = range.and_then(|r| r.strip_prefix("bytes=")?.split_once('-')).and_then(|(a, b)| Some((a.parse::<usize>().ok()?, b.parse::<usize>().ok()?.min(whole - 1))));
        let (start, end) = span.unwrap_or((0, whole - 1));
        let part = &bytes[start..=end];
        let code = if span.is_some() { "206 Partial Content" } else { "200 OK" };
        write!(to, "HTTP/1.1 {code}\r\ncontent-length: {}\r\naccept-ranges: bytes\r\n", part.len())?;
        if span.is_some() {
            write!(to, "content-range: bytes {start}-{end}/{whole}\r\n")?;
        }
        write!(to, "\r\n")?;
        let begun = Instant::now();
        let cut = f.cut.filter(|c| part.len() > *c && !self.state.lock().unwrap().cut_at.contains(&start));
        let mut sent = 0;
        for piece in part.chunks(32 << 10) {
            if cut.is_some_and(|c| sent >= c) {
                self.state.lock().unwrap().cut_at.push(start);
                self.note(&format!("broke off after {sent} bytes"));
                return Ok(false);
            }
            to.write_all(piece)?;
            sent += piece.len();
            if let Some(pace) = f.slow {
                let due = Duration::from_secs_f64(sent as f64 / pace as f64);
                std::thread::sleep(due.saturating_sub(begun.elapsed()));
            }
        }
        Ok(true)
    }
}

/// The files of a release of the launcher itself. `version.txt` is what the program passes for in a test run, and
/// with `dies.txt` it never comes up.
pub fn own_files(version: &str, program: &[u8], dies: bool) -> Vec<(String, Vec<u8>)> {
    let exe = format!("{ID}{}", std::env::consts::EXE_SUFFIX);
    let mut files = vec![(exe, program.to_vec()), ("README.txt".into(), format!("{NAME} {version}\r\n").into_bytes()), ("version.txt".into(), version.as_bytes().to_vec())];
    if dies {
        files.push(("dies.txt".into(), b"x".to_vec()));
    }
    let list: String = files.iter().map(|(n, _)| format!("{n}\r\n")).chain(["files.txt\r\n".to_owned()]).collect();
    files.push(("files.txt".into(), list.into_bytes()));
    files
}

pub fn program_name() -> String {
    format!("testport{}", std::env::consts::EXE_SUFFIX)
}

fn answer(to: &mut TcpStream, code: &str, heads: &[(&str, &str)], body: &[u8]) -> std::io::Result<()> {
    write!(to, "HTTP/1.1 {code}\r\ncontent-length: {}\r\n", body.len())?;
    for (k, v) in heads {
        write!(to, "{k}: {v}\r\n")?;
    }
    write!(to, "\r\n")?;
    to.write_all(body)
}

/// A release as the owner's ports make them: no folder on top, and backslashes in the names.
pub fn make_zip(version: &str, program: &[u8], size: usize, bad_name: bool) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let plain = SimpleFileOptions::default();
    let readme = format!("\u{feff}Testport {version} - a stand-in for a port\r\n\r\nNothing to see.\r\n");
    let mut noise: u64 = version.bytes().fold(0x9e37_79b9_7f4a_7c15, |a, b| (a ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)) | 1;
    let mut bytes = vec![0u8; size];
    for b in bytes.chunks_mut(8) {
        noise ^= noise << 13;
        noise ^= noise >> 7;
        noise ^= noise << 17;
        b.copy_from_slice(&noise.to_le_bytes()[..b.len()]);
    }
    let only = if version.starts_with("1.0") { r"parts\old.bin" } else { r"parts\new.bin" };
    let names: [(&str, &[u8]); 5] = [(&program_name(), program), ("README.txt", readme.as_bytes()), (r"parts\a.bin", &bytes), (r"parts\b.bin", version.as_bytes()), (only, b"x")];
    for (name, content) in names {
        z.start_file(name, plain).unwrap();
        z.write_all(content).unwrap();
    }
    if bad_name {
        z.start_file(r"..\..\evil.txt", plain).unwrap();
        z.write_all(b"evil").unwrap();
    }
    z.finish().unwrap().into_inner()
}
