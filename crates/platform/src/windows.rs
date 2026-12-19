//! Windows.

use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::{CloseHandle, HWND, INVALID_HANDLE_VALUE, MAX_PATH};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DwmSetWindowAttribute};
use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_HIDDEN, GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumePathNameW, SetFileAttributesW};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows_sys::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegEnumValueW, RegOpenKeyExW};
use windows_sys::Win32::System::SystemInformation::{ComputerNamePhysicalDnsHostname, GetComputerNameExW};
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
use windows_sys::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_LocalAppData, FOLDERID_Profile, FOLDERID_Programs, FOLDERID_RoamingAppData, FOLDERID_SavedGames,
    KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath, ShellExecuteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    HWND_BOTTOM, MB_ICONERROR, MB_OK, MessageBoxW, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetWindowPos,
};
use windows_sys::core::GUID;

use crate::Process;

/// A removable or fixed drive, as `GetDriveTypeW` answers.
const DRIVE_FIXED: u32 = 3;

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain(std::iter::once(0)).collect()
}

fn from_wide(text: &[u16]) -> OsString {
    OsString::from_wide(&text[..text.iter().position(|&c| c == 0).unwrap_or(text.len())])
}

pub struct KnownFolders {
    pub home: PathBuf,
    pub roaming: PathBuf,
    pub local: PathBuf,
    pub documents: PathBuf,
    pub saved_games: PathBuf,
    pub downloads: PathBuf,
    pub desktop: PathBuf,
    pub start_menu: PathBuf,
}

fn known(id: &GUID, or: impl FnOnce() -> PathBuf) -> PathBuf {
    let mut p: *mut u16 = std::ptr::null_mut();
    // Windows allocates the text, which is copied and given back whatever the answer was.
    let found = unsafe { SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY as u32, std::ptr::null_mut(), &mut p) } >= 0 && !p.is_null();
    let path = found.then(|| {
        let mut n = 0;
        while unsafe { *p.add(n) } != 0 {
            n += 1;
        }
        PathBuf::from(OsString::from_wide(unsafe { std::slice::from_raw_parts(p, n) }))
    });
    unsafe { CoTaskMemFree(p.cast()) };
    path.unwrap_or_else(or)
}

pub fn known_folders() -> KnownFolders {
    let home = known(&FOLDERID_Profile, || std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\")));
    KnownFolders {
        roaming: known(&FOLDERID_RoamingAppData, || home.join(r"AppData\Roaming")),
        local: known(&FOLDERID_LocalAppData, || home.join(r"AppData\Local")),
        documents: known(&FOLDERID_Documents, || home.join("Documents")),
        saved_games: known(&FOLDERID_SavedGames, || home.join("Saved Games")),
        downloads: known(&FOLDERID_Downloads, || home.join("Downloads")),
        desktop: known(&FOLDERID_Desktop, || home.join("Desktop")),
        start_menu: known(&FOLDERID_Programs, || home.join(r"AppData\Roaming\Microsoft\Windows\Start Menu\Programs")),
        home,
    }
}

/// The top folders of the PC's own drives (no network, optical or removable drives).
pub fn drives() -> Vec<PathBuf> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| format!("{}:\\", (b'A' + i) as char))
        .filter(|d| unsafe { GetDriveTypeW(wide(d).as_ptr()) } == DRIVE_FIXED)
        .map(PathBuf::from)
        .collect()
}

/// The nearest folder of a path that exists already.
fn existing(path: &Path) -> PathBuf {
    path.ancestors().find(|p| p.exists()).map(Path::to_path_buf).unwrap_or_else(|| path.to_path_buf())
}

/// The free space where `path` is, or would be.
pub fn free_space(path: &Path) -> std::io::Result<u64> {
    let mut free = 0u64;
    let there = wide(existing(path));
    match unsafe { GetDiskFreeSpaceExW(there.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) } {
        0 => Err(std::io::Error::last_os_error()),
        _ => Ok(free),
    }
}

/// Whether two places are on the same drive, where a file can move from one to the other at once.
pub fn same_drive(a: &Path, b: &Path) -> bool {
    let volume = |p: &Path| {
        let mut out = [0u16; MAX_PATH as usize + 1];
        let ok = unsafe { GetVolumePathNameW(wide(existing(p)).as_ptr(), out.as_mut_ptr(), out.len() as u32) };
        (ok != 0).then(|| from_wide(&out).to_ascii_lowercase())
    };
    volume(a).is_some() && volume(a) == volume(b)
}

fn shell_open(what: &OsStr) -> std::io::Result<()> {
    let (verb, what) = (wide("open"), wide(what));
    let answer = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), what.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) } as usize;
    if answer > 32 { Ok(()) } else { Err(std::io::Error::other(format!("Windows could not open it ({answer})"))) }
}

pub fn open_folder(path: &Path) -> std::io::Result<()> {
    if !path.is_dir() {
        return Err(std::io::Error::from(std::io::ErrorKind::NotFound));
    }
    shell_open(path.as_os_str())
}

/// Opens a web page in the player's browser. Anything that isn't `https://` is refused.
pub fn open_url(url: &str) -> std::io::Result<()> {
    if !url.starts_with("https://") {
        return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput));
    }
    shell_open(OsStr::new(url))
}

/// Keeps a folder of the launcher's own out of the player's sight.
pub fn hide(path: &Path) {
    unsafe { SetFileAttributesW(wide(path).as_ptr(), FILE_ATTRIBUTE_HIDDEN) };
}

pub fn user_name() -> String {
    std::env::var("USERNAME").unwrap_or_default()
}

pub fn computer_name() -> String {
    let mut out = [0u16; 256];
    let mut n = out.len() as u32;
    match unsafe { GetComputerNameExW(ComputerNamePhysicalDnsHostname, out.as_mut_ptr(), &mut n) } {
        0 => String::new(),
        _ => from_wide(&out).to_string_lossy().into_owned(),
    }
}

/// Every running program whose path Windows lets this user see.
pub fn processes() -> Vec<Process> {
    let mut found = Vec::new();
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return found;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(list, &mut e) != 0;
        while more {
            if let Some(program) = program_of(e.th32ProcessID) {
                found.push(Process { id: e.th32ProcessID, program });
            }
            more = Process32NextW(list, &mut e) != 0;
        }
        CloseHandle(list);
    }
    found
}

fn program_of(id: u32) -> Option<PathBuf> {
    unsafe {
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id);
        if p.is_null() {
            return None;
        }
        let mut out = [0u16; 1024];
        let mut n = out.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, out.as_mut_ptr(), &mut n) != 0;
        CloseHandle(p);
        ok.then(|| PathBuf::from(OsString::from_wide(&out[..n as usize])))
    }
}

/// Programs the player has started from Explorer, which Windows remembers with their paths. Where a
/// port unzipped by hand lies is usually here.
pub fn started_programs() -> Vec<PathBuf> {
    let mut found = Vec::new();
    let path = wide(r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache");
    unsafe {
        let mut key: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return found;
        }
        let mut name = vec![0u16; 32768];
        for i in 0.. {
            let mut n = name.len() as u32;
            if RegEnumValueW(key, i, name.as_mut_ptr(), &mut n, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) != 0 {
                break;
            }
            let text = String::from_utf16_lossy(&name[..n as usize]);
            if let Some(program) = text.strip_suffix(".FriendlyAppName") {
                found.push(PathBuf::from(program));
            }
        }
        RegCloseKey(key);
    }
    found
}

/// For a failure before the launcher has a window to say it in.
pub fn message_box(title: &str, text: &str) {
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide(title).as_ptr(), MB_OK | MB_ICONERROR) };
}

/// The launcher's own window, for the few things the window library doesn't do.
pub struct Window(HWND);

impl Window {
    pub fn from_raw(handle: isize) -> Window {
        Window(handle as HWND)
    }

    /// Windows 11 draws the title bar in the launcher's own colours. Windows 10 ignores it.
    pub fn colour_title_bar(&self, ground: [u8; 3], text: [u8; 3]) {
        for (what, [r, g, b]) in [(DWMWA_CAPTION_COLOR, ground), (DWMWA_TEXT_COLOR, text)] {
            let colour = u32::from_le_bytes([r, g, b, 0]);
            unsafe { DwmSetWindowAttribute(self.0, what as u32, (&raw const colour).cast(), 4) };
        }
    }

    /// Behind every other window, without taking the focus (test runs).
    pub fn send_to_back(&self) {
        unsafe { SetWindowPos(self.0, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_system_answers() {
        let k = known_folders();
        assert!(k.home.is_dir() && k.roaming.is_dir() && k.local.is_dir());
        assert!(free_space(&k.home.join("not there").join("at all")).unwrap() > 0);
        assert!(same_drive(&k.home, &k.roaming.join("not there")));
        assert!(drives().iter().any(|d| k.home.starts_with(d)));
        let me = std::env::current_exe().unwrap();
        assert!(processes().iter().any(|p| p.id == std::process::id() && crate::plain(&p.program) == crate::plain(&me)));
        assert!(crate::processes_in(me.parent().unwrap()).iter().any(|p| p.id == std::process::id()));
        assert!(open_url("file:///C:/Windows/System32/calc.exe").is_err());
    }
}
