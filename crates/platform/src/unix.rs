//! Linux and macOS. Enough for the shared code to build and run: the parts a player would notice are
//! finished when those builds start.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::{Monitor, Process};

pub struct KnownFolders {
    pub home: PathBuf,
    pub roaming: PathBuf,
    pub local: PathBuf,
    pub documents: PathBuf,
    pub saved_games: PathBuf,
    pub downloads: PathBuf,
    pub desktop: PathBuf,
    pub start_menu: PathBuf,
    pub pictures: PathBuf,
    pub videos: PathBuf,
}

fn from_env(name: &str, or: impl FnOnce() -> PathBuf) -> PathBuf {
    std::env::var_os(name).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(or)
}

pub fn known_folders() -> KnownFolders {
    let home = from_env("HOME", || PathBuf::from("/"));
    let mac = cfg!(target_os = "macos");
    let support = home.join("Library/Application Support");
    KnownFolders {
        roaming: if mac { support } else { from_env("XDG_CONFIG_HOME", || home.join(".config")) },
        local: if mac { home.join("Library/Caches") } else { from_env("XDG_DATA_HOME", || home.join(".local/share")) },
        documents: from_env("XDG_DOCUMENTS_DIR", || home.join("Documents")),
        saved_games: from_env("XDG_DATA_HOME", || home.join(".local/share")),
        downloads: from_env("XDG_DOWNLOAD_DIR", || home.join("Downloads")),
        desktop: from_env("XDG_DESKTOP_DIR", || home.join("Desktop")),
        pictures: from_env("XDG_PICTURES_DIR", || home.join("Pictures")),
        videos: from_env("XDG_VIDEOS_DIR", || home.join(if mac { "Movies" } else { "Videos" })),
        start_menu: if mac { home.join("Applications") } else { from_env("XDG_DATA_HOME", || home.join(".local/share")).join("applications") },
        home,
    }
}

pub fn drives() -> Vec<PathBuf> {
    vec![PathBuf::from("/")]
}

/// The free space where `path` is, or would be.
pub fn free_space(path: &Path) -> std::io::Result<u64> {
    let there = path.ancestors().find(|p| p.exists()).unwrap_or(Path::new("/"));
    let out = Command::new("df").arg("-Pk").arg(there).output()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let free = text.lines().nth(1).and_then(|l| l.split_whitespace().nth(3)).and_then(|n| n.parse::<u64>().ok());
    free.map(|k| k * 1024).ok_or_else(|| std::io::Error::other("no answer from df"))
}

pub fn same_drive(a: &Path, b: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let dev = |p: &Path| p.ancestors().find_map(|x| std::fs::metadata(x).ok()).map(|m| m.dev());
    dev(a).is_some() && dev(a) == dev(b)
}

fn open(what: &std::ffi::OsStr) -> std::io::Result<()> {
    Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" }).arg(what).spawn().map(|_| ())
}

pub fn open_folder(path: &Path) -> std::io::Result<()> {
    open(path.as_os_str())
}

/// Opens the folder a file is in, with the file marked in it where the system has a way for that.
pub fn show_file(file: &Path, _quietly: bool) -> std::io::Result<()> {
    if cfg!(target_os = "macos") { std::process::Command::new("open").arg("-R").arg(file).spawn().map(drop) } else { open_folder(file.parent().unwrap_or(file)) }
}

/// Nothing keeps a system other than Windows from noting a program that fails.
pub fn errors_noted(_command: &mut std::process::Command) {}

/// What the system has written down about a program that failed. Nobody is asked here yet.
pub fn failed(_process: u32) -> Vec<String> {
    Vec::new()
}

pub fn open_url(url: &str) -> std::io::Result<()> {
    open(url.as_ref())
}

/// A name that starts with a dot is hidden already.
pub fn hide(_path: &Path) {}

pub fn user_name() -> String {
    std::env::var("USER").unwrap_or_default()
}

pub fn computer_name() -> String {
    std::fs::read_to_string("/etc/hostname").unwrap_or_default().trim().to_owned()
}

pub fn processes() -> Vec<Process> {
    let Ok(dir) = std::fs::read_dir("/proc") else { return Vec::new() };
    dir.flatten()
        .filter_map(|e| Some(Process { id: e.file_name().to_str()?.parse().ok()?, program: std::fs::read_link(e.path().join("exe")).ok()? }))
        .collect()
}

/// Filled in with these systems' builds: until then a game's own choice of monitor stays as it is.
pub fn monitors() -> Vec<Monitor> {
    Vec::new()
}

pub fn graphics_cards() -> Vec<String> {
    Vec::new()
}

/// Which card draws is left to the library here, until these systems have builds.
pub fn cards() -> Vec<crate::Card> {
    Vec::new()
}

pub fn when_crashed(_notes: Vec<(std::fs::File, String)>, _next: Option<(&Path, [Vec<std::ffi::OsString>; 2], u32)>) {}

/// The system does that itself, as the program ends right after.
pub fn leave_place() {}

pub fn when_crashed_nothing() {}

pub fn take_from_system() {}

pub fn this_thread() -> u32 {
    0
}

pub fn where_is(_thread: u32) -> String {
    String::new()
}

pub fn when_crashed_quietly(_on: bool) {}

pub fn when_crashed_say(_lines: &[&str]) {}

pub fn end_now(code: u32) -> ! {
    std::process::exit(code as i32)
}

pub fn system_version() -> String {
    std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default().trim().to_owned()
}

/// A window that is never shown, to draw into. Not needed here yet.
pub struct Unseen;

impl Unseen {
    pub fn new(_width: i32, _height: i32) -> Option<Unseen> {
        None
    }

    pub fn raw(&self) -> isize {
        0
    }
}

/// A helper program without a window of its own. There is nothing to do for that here.
pub fn unseen(_command: &mut Command, _waited_for: bool) {}

pub fn let_in_front(_id: u32) {}

pub fn keep_awake(_on: bool) {}

/// Gives the memory this program doesn't need at the moment to the others. The system does so by itself.
pub fn give_memory_back() {}

/// The same for sound devices.
pub fn sound_devices() -> Vec<(String, String)> {
    Vec::new()
}

/// Asks a program to close, as its window's close button does (test runs).
pub fn ask_to_close(id: u32) {
    _ = Command::new("kill").arg(id.to_string()).status();
}

/// Programs the player has started before. Nothing to ask on these systems.
pub fn started_programs() -> Vec<PathBuf> {
    Vec::new()
}

/// A line to another program on this PC, such as Discord.
pub struct Line(std::os::unix::net::UnixStream, Vec<u8>);

impl Line {
    pub fn open(name: &str) -> std::io::Result<Line> {
        let folder = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"].iter().find_map(std::env::var_os).map_or_else(|| PathBuf::from("/tmp"), PathBuf::from);
        // Discord out of a Flatpak or a Snap has its line in a folder of its own.
        let places = [folder.join(name), folder.join("app/com.discordapp.Discord").join(name), folder.join("snap.discord").join(name)];
        let at = places.iter().find(|p| p.exists()).ok_or(std::io::ErrorKind::NotFound)?;
        let s = std::os::unix::net::UnixStream::connect(at)?;
        s.set_nonblocking(true)?;
        Ok(Line(s, Vec::new()))
    }

    pub fn send(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        std::io::Write::write_all(&mut self.0, bytes)
    }

    /// How many bytes are there to be taken. An error once the other side is gone.
    pub fn waiting(&mut self) -> std::io::Result<usize> {
        let mut piece = [0; 4096];
        loop {
            match std::io::Read::read(&mut self.0, &mut piece) {
                Ok(0) => return Err(std::io::ErrorKind::BrokenPipe.into()),
                Ok(n) => self.1.extend(&piece[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => return Ok(self.1.len()),
                Err(e) => return Err(e),
            }
        }
    }

    pub fn take(&mut self, bytes: usize) -> std::io::Result<Vec<u8>> {
        let since = std::time::Instant::now();
        while self.waiting()? < bytes {
            if since.elapsed().as_secs() > 5 {
                return Err(std::io::ErrorKind::TimedOut.into());
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        Ok(self.1.drain(..bytes).collect())
    }
}

/// Where Steam is, if it was ever started here.
pub fn steam_folder() -> Option<PathBuf> {
    let home = from_env("HOME", PathBuf::new);
    [".local/share/Steam", ".steam/steam", ".var/app/com.valvesoftware.Steam/.local/share/Steam", "Library/Application Support/Steam"].iter().map(|p| home.join(p)).find(|p| p.is_dir())
}

/// What a shortcut's file name ends with. macOS has no such files.
pub const SHORTCUT: &str = if cfg!(target_os = "macos") { "" } else { ".desktop" };

/// Makes a shortcut that starts a program with these words.
pub fn make_shortcut(at: &Path, program: &Path, args: &str, about: &str, icon: Option<&Path>) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let name = at.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let icon = icon.map(|i| format!("Icon={}\n", i.display())).unwrap_or_default();
    std::fs::write(at, format!("[Desktop Entry]\nType=Application\nName={name}\nComment={about}\nExec=\"{}\" {args}\n{icon}Categories=Game;\n", program.display()))?;
    std::fs::set_permissions(at, std::fs::Permissions::from_mode(0o755))
}

/// The key held down on the number pad. Not known here yet.
pub fn number_pad() -> Option<u8> {
    None
}

/// What stands on the player's own keyboard where an American one has this letter. Not known here yet.
pub fn sign_on(_: char) -> Option<char> {
    None
}

pub fn message_box(title: &str, text: &str) {
    eprintln!("{title}\n{text}");
}

pub fn ask(title: &str, text: &str) -> bool {
    message_box(title, text);
    false
}

/// The launcher's own window, for the few things the window library doesn't do.
pub struct Window;

/// The one launcher for its folders. A lock on a file, which the system lifts when the program ends.
pub struct First(Option<std::fs::File>);

/// Takes that place under a name, unless there is one already.
pub fn be_first(name: &str) -> Option<First> {
    let folder = from_env("XDG_RUNTIME_DIR", std::env::temp_dir);
    let Ok(file) = std::fs::File::create(folder.join(format!("{name}.lock"))) else { return Some(First(None)) };
    match file.try_lock() {
        Err(std::fs::TryLockError::WouldBlock) => None,
        _ => Some(First(Some(file))),
    }
}

impl First {
    /// Gives the place free for another one before this one ends.
    pub fn leave(&self) {
        if let Some(f) = &self.0 {
            _ = f.unlock();
        }
    }

    /// Waits until the launcher is opened again. Coming to the front then is finished with these builds.
    pub fn opened_again(&self) -> bool {
        false
    }
}

impl Window {
    pub fn from_raw(_handle: isize) -> Window {
        Window
    }
    pub fn use_program_icon(&self) {}
    pub fn colour_title_bar(&self, _ground: [u8; 3], _text: [u8; 3]) {}
    pub fn send_to_back(&self) {}
    pub fn show_quietly(&self, _there: bool) {}
}
