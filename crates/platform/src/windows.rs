//! Windows.

use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicPtr, Ordering};

use windows_sys::Win32::Devices::Display::{
    DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME,
    DISPLAYCONFIG_TARGET_DEVICE_NAME, DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QDC_ONLY_ACTIVE_PATHS, QueryDisplayConfig,
};
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, INVALID_HANDLE_VALUE, LPARAM, MAX_PATH, RECT, WAIT_OBJECT_0};
use windows_sys::Win32::Graphics::Dwm::{DWMWA_CAPTION_COLOR, DWMWA_TEXT_COLOR, DwmSetWindowAttribute};
use windows_sys::Win32::Graphics::Gdi::{
    DEVMODEW, DISPLAY_DEVICEW, DM_INTERLACED, ENUM_CURRENT_SETTINGS, EnumDisplayDevicesW, EnumDisplayMonitors, EnumDisplaySettingsExW, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
use windows_sys::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_HIDDEN, GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumePathNameW, SetFileAttributesW};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyExW, RegEnumValueW, RegGetValueW, RegOpenKeyExW,
};
use windows_sys::Win32::System::Pipes::PeekNamedPipe;
use windows_sys::Win32::System::Power::{ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
use windows_sys::Win32::System::SystemInformation::{ComputerNamePhysicalDnsHostname, GetComputerNameExW};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, GetCurrentProcess, INFINITE, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, SetEvent, SetProcessWorkingSetSize, WaitForSingleObject,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, MAPVK_VK_TO_CHAR, MAPVK_VSC_TO_VK, MapVirtualKeyW, VK_NUMPAD0};
use windows_sys::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_LocalAppData, FOLDERID_Pictures, FOLDERID_Profile, FOLDERID_Programs, FOLDERID_RoamingAppData,
    FOLDERID_SavedGames, FOLDERID_Videos, FOLDERID_Windows, KF_FLAG_DONT_VERIFY, SHGetKnownFolderPath, ShellExecuteW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    ASFW_ANY, AllowSetForegroundWindow, CreateWindowExW, DestroyWindow, EnumWindows, GetWindowThreadProcessId, HWND_BOTTOM, ICON_BIG, ICON_SMALL, IDYES, IMAGE_ICON, IsWindowVisible, LoadImageW, MB_ICONERROR, MB_OK, MB_SETFOREGROUND,
    MB_YESNO, MONITORINFOF_PRIMARY, MessageBoxW, PostMessageW, SM_CXICON, SM_CXSMICON, SW_SHOWMINNOACTIVE, SW_SHOWNOACTIVATE, SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SendMessageW, SetWindowPos,
    ShowWindowAsync, WM_CLOSE, WM_SETICON, WS_POPUP,
};
use windows_sys::core::{BOOL, GUID};

use crate::{Monitor, Process};

mod cards;
mod crash;
mod failed;
pub use cards::{cards, take_from_system};
pub use failed::failed;
pub use crash::{end_now, this_thread, when_crashed, when_crashed_nothing, when_crashed_quietly, when_crashed_say, where_is};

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
    pub pictures: PathBuf,
    pub videos: PathBuf,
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
        pictures: known(&FOLDERID_Pictures, || home.join("Pictures")),
        videos: known(&FOLDERID_Videos, || home.join("Videos")),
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

fn shell_open(what: &OsStr, with: &OsStr, how: i32) -> std::io::Result<()> {
    let (verb, what, with) = (wide("open"), wide(what), wide(with));
    let answer = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), what.as_ptr(), with.as_ptr(), std::ptr::null(), how) } as usize;
    if answer > 32 { Ok(()) } else { Err(std::io::Error::other(format!("Windows could not open it ({answer})"))) }
}

pub fn open_folder(path: &Path) -> std::io::Result<()> {
    if !path.is_dir() {
        return Err(std::io::Error::from(std::io::ErrorKind::NotFound));
    }
    shell_open(path.as_os_str(), OsStr::new(""), SW_SHOWNORMAL)
}

/// What Explorer is told to open a file's folder with the file marked. It reads that its own way, so it is written out
/// whole, and every stroke leans its way.
fn marked(file: &Path) -> OsString {
    let file: Vec<u16> = file.as_os_str().encode_wide().map(|c| if c == u16::from(b'/') { u16::from(b'\\') } else { c }).collect();
    let mut all = OsString::from("/select,\"");
    all.push(OsString::from_wide(&file));
    all.push("\"");
    all
}

/// Opens the folder a file is in, with the file marked in it. Quietly the folder comes up minimized, for a try of the
/// launcher that stays behind every other window.
pub fn show_file(file: &Path, quietly: bool) -> std::io::Result<()> {
    if !file.is_file() {
        return Err(std::io::Error::from(std::io::ErrorKind::NotFound));
    }
    let explorer = known(&FOLDERID_Windows, || PathBuf::from(r"C:\Windows")).join("explorer.exe");
    shell_open(explorer.as_os_str(), &marked(file), if quietly { SW_SHOWMINNOACTIVE } else { SW_SHOWNORMAL })
}

/// Opens a web page in the player's browser. Anything that isn't `https://` is refused.
pub fn open_url(url: &str) -> std::io::Result<()> {
    if !url.starts_with("https://") {
        return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput));
    }
    shell_open(OsStr::new(url), OsStr::new(""), SW_SHOWNORMAL)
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

/// The monitors there are now, the main one first, each with what it can show.
pub fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn one(m: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        let mut i: MONITORINFOEXW = unsafe { std::mem::zeroed() };
        i.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        if unsafe { GetMonitorInfoW(m, (&raw mut i).cast()) } != 0 {
            let id = from_wide(&i.szDevice).to_string_lossy().into_owned();
            let main = i.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0;
            unsafe { &mut *(list as *mut Vec<(Monitor, i32)>) }.push((Monitor { name: id.clone(), modes: modes(&id), now: shown_now(&id), hdr: None, id, main }, i.monitorInfo.rcMonitor.left));
        }
        1
    }
    let mut list: Vec<(Monitor, i32)> = Vec::new();
    unsafe { EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(one), &raw mut list as LPARAM) };
    list.sort_by_key(|(m, left)| (!m.main, *left));
    let names = monitor_names();
    let named = |m: Monitor| match names.iter().find(|(id, ..)| *id == m.id) {
        Some((_, n, hdr)) => Monitor { name: if n.is_empty() { m.name } else { n.clone() }, hdr: *hdr, ..m },
        None => m,
    };
    list.into_iter().map(|(m, _)| named(m)).collect()
}

fn shown_now(id: &str) -> (u32, u32, u32) {
    let mut m: DEVMODEW = unsafe { std::mem::zeroed() };
    m.dmSize = size_of::<DEVMODEW>() as u16;
    unsafe { EnumDisplaySettingsExW(wide(id).as_ptr(), ENUM_CURRENT_SETTINGS, &mut m, 0) };
    (m.dmPelsWidth, m.dmPelsHeight, m.dmDisplayFrequency)
}

/// What the graphics cards are called.
pub fn graphics_cards() -> Vec<String> {
    let mut found: Vec<String> = cards().into_iter().filter(|c| !c.software).map(|c| c.name).collect();
    if !found.is_empty() {
        return found;
    }
    // Those with a monitor.
    for i in 0..64 {
        let mut d: DISPLAY_DEVICEW = unsafe { std::mem::zeroed() };
        d.cb = size_of::<DISPLAY_DEVICEW>() as u32;
        if unsafe { EnumDisplayDevicesW(std::ptr::null(), i, &mut d, 0) } == 0 {
            break;
        }
        let name = from_wide(&d.DeviceString).to_string_lossy().trim().to_owned();
        if !name.is_empty() && !found.contains(&name) {
            found.push(name);
        }
    }
    found
}

/// A helper program without a console window of its own. Unless somebody waits for it, it leaves the rest of the PC its
/// share.
pub fn unseen(command: &mut std::process::Command, waited_for: bool) {
    use std::os::windows::process::CommandExt as _;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x4000;
    command.creation_flags(CREATE_NO_WINDOW | if waited_for { 0 } else { BELOW_NORMAL_PRIORITY_CLASS });
}

/// Has Windows write down what it knows of a program that fails. One started by somebody who wants nothing said of
/// errors would pass that on to every program it starts.
pub fn errors_noted(command: &mut std::process::Command) {
    use std::os::windows::process::CommandExt as _;
    const CREATE_DEFAULT_ERROR_MODE: u32 = 0x0400_0000;
    command.creation_flags(CREATE_DEFAULT_ERROR_MODE);
}

/// Lets a program that was just started come to the front, which only the one in front may allow.
pub fn let_in_front(id: u32) {
    unsafe { AllowSetForegroundWindow(id) };
}

/// Keeps the PC from going to sleep while long work goes on in this thread.
pub fn keep_awake(on: bool) {
    unsafe { SetThreadExecutionState(if on { ES_CONTINUOUS | ES_SYSTEM_REQUIRED } else { ES_CONTINUOUS }) };
}

/// Gives the memory this program doesn't need at the moment to the others. It comes back by itself.
pub fn give_memory_back() {
    unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
}

fn modes(id: &str) -> Vec<(u32, u32, u32)> {
    let id = wide(id);
    let mut all = Vec::new();
    for i in 0..4096 {
        let mut m: DEVMODEW = unsafe { std::mem::zeroed() };
        m.dmSize = size_of::<DEVMODEW>() as u16;
        if unsafe { EnumDisplaySettingsExW(id.as_ptr(), i, &mut m, 0) } == 0 {
            break;
        }
        let interlaced = unsafe { m.Anonymous2.dmDisplayFlags } & DM_INTERLACED != 0;
        if m.dmBitsPerPel == 32 && !interlaced && m.dmPelsWidth >= 640 && m.dmPelsHeight >= 480 && m.dmDisplayFrequency > 1 {
            all.push((m.dmPelsWidth, m.dmPelsHeight, m.dmDisplayFrequency));
        }
    }
    all.sort_by_key(|(w, h, hz)| std::cmp::Reverse((w * h, *w, *hz)));
    all.dedup();
    all
}

/// The names the monitors give themselves, by the system's name for them, and whether they show HDR.
fn monitor_names() -> Vec<(String, String, Option<bool>)> {
    let mut names = Vec::new();
    unsafe {
        let (mut paths, mut modes) = (0u32, 0u32);
        if GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes) != 0 {
            return names;
        }
        let mut path: Vec<DISPLAYCONFIG_PATH_INFO> = vec![std::mem::zeroed(); paths as usize];
        let mut mode: Vec<DISPLAYCONFIG_MODE_INFO> = vec![std::mem::zeroed(); modes as usize];
        if QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut paths, path.as_mut_ptr(), &mut modes, mode.as_mut_ptr(), std::ptr::null_mut()) != 0 {
            return names;
        }
        for p in path.iter().take(paths as usize) {
            let mut from: DISPLAYCONFIG_SOURCE_DEVICE_NAME = std::mem::zeroed();
            from.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME;
            from.header.size = size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32;
            (from.header.adapterId, from.header.id) = (p.sourceInfo.adapterId, p.sourceInfo.id);
            let mut to: DISPLAYCONFIG_TARGET_DEVICE_NAME = std::mem::zeroed();
            to.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME;
            to.header.size = size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32;
            (to.header.adapterId, to.header.id) = (p.targetInfo.adapterId, p.targetInfo.id);
            if DisplayConfigGetDeviceInfo(&mut from.header) == 0 && DisplayConfigGetDeviceInfo(&mut to.header) == 0 {
                let text = |t: &[u16]| from_wide(t).to_string_lossy().trim().to_owned();
                let mut colour: DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO = std::mem::zeroed();
                colour.header.r#type = DISPLAYCONFIG_DEVICE_INFO_GET_ADVANCED_COLOR_INFO;
                colour.header.size = size_of::<DISPLAYCONFIG_GET_ADVANCED_COLOR_INFO>() as u32;
                (colour.header.adapterId, colour.header.id) = (p.targetInfo.adapterId, p.targetInfo.id);
                // The second bit says it is on, the third that it is only wide colours on an ordinary screen.
                let hdr = (DisplayConfigGetDeviceInfo(&mut colour.header) == 0).then_some(colour.Anonymous.value & 0b110 == 0b010);
                names.push((text(&from.viewGdiDeviceName), text(&to.monitorFriendlyDeviceName), hdr));
            }
        }
    }
    names
}

/// The sound devices that are there now, by the name Windows' sound system gives them and the name
/// a player knows them by.
pub fn sound_devices() -> Vec<(String, String)> {
    const ALL: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render";
    /// The state of a device that can be used now.
    const THERE: u32 = 1;
    let mut found = Vec::new();
    unsafe {
        let mut key: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide(ALL).as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return found;
        }
        for i in 0.. {
            let mut name = [0u16; 128];
            let mut n = name.len() as u32;
            if RegEnumKeyExW(key, i, name.as_mut_ptr(), &mut n, std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) != 0 {
                break;
            }
            let id = String::from_utf16_lossy(&name[..n as usize]);
            let mut state = 0u32;
            let mut size = 4u32;
            let got = RegGetValueW(key, wide(&id).as_ptr(), wide("DeviceState").as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&raw mut state).cast(), &mut size);
            if got != 0 || state != THERE {
                continue;
            }
            // What it is, such as Speakers, and whose it is, such as the sound card.
            let of = wide(format!(r"{id}\Properties"));
            let what = registry_text(key, &of, "{a45c254e-df1c-4efd-8020-67d146a850e0},2");
            let whose = registry_text(key, &of, "{b3f8fa53-0004-438e-9003-51a46e139bfc},6");
            let name = match (what, whose) {
                (Some(a), Some(b)) => format!("{a} ({b})"),
                (Some(a), None) | (None, Some(a)) => a,
                (None, None) => continue,
            };
            found.push((format!("{{0.0.0.00000000}}.{id}"), name));
        }
        RegCloseKey(key);
    }
    found.sort_by(|a, b| a.1.cmp(&b.1));
    found
}

/// Where Steam is, if it was ever started here.
pub fn steam_folder() -> Option<PathBuf> {
    unsafe { registry_text(HKEY_CURRENT_USER, &wide(r"Software\Valve\Steam"), "SteamPath") }.map(|p| PathBuf::from(p.replace('/', "\\"))).filter(|p| p.is_dir())
}

unsafe fn registry_text(key: HKEY, of: &[u16], name: &str) -> Option<String> {
    let mut text = [0u16; 512];
    let mut size = size_of_val(&text) as u32;
    let got = unsafe { RegGetValueW(key, of.as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), text.as_mut_ptr().cast(), &mut size) };
    (got == 0).then(|| from_wide(&text).to_string_lossy().trim().to_owned()).filter(|t| !t.is_empty())
}

/// Asks a program to close, as its window's close button does (test runs).
pub fn ask_to_close(id: u32) {
    unsafe extern "system" fn one(w: HWND, wanted: LPARAM) -> BOOL {
        let mut id = 0u32;
        unsafe {
            GetWindowThreadProcessId(w, &mut id);
            if id as LPARAM == wanted && IsWindowVisible(w) != 0 {
                PostMessageW(w, WM_CLOSE, 0, 0);
            }
        }
        1
    }
    unsafe { EnumWindows(Some(one), id as LPARAM) };
}

/// A line to another program on this PC, such as Discord.
pub struct Line(std::fs::File);

impl Line {
    pub fn open(name: &str) -> std::io::Result<Line> {
        std::fs::File::options().read(true).write(true).open(format!(r"\\.\pipe\{name}")).map(Line)
    }

    pub fn send(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        std::io::Write::write_all(&mut self.0, bytes)
    }

    /// How many bytes are there to be taken. An error once the other side is gone.
    pub fn waiting(&mut self) -> std::io::Result<usize> {
        use std::os::windows::io::AsRawHandle;
        let mut n = 0;
        let ok = unsafe { PeekNamedPipe(self.0.as_raw_handle(), std::ptr::null_mut(), 0, std::ptr::null_mut(), &mut n, std::ptr::null_mut()) };
        if ok == 0 { Err(std::io::Error::last_os_error()) } else { Ok(n as usize) }
    }

    pub fn take(&mut self, bytes: usize) -> std::io::Result<Vec<u8>> {
        let mut out = vec![0; bytes];
        std::io::Read::read_exact(&mut self.0, &mut out)?;
        Ok(out)
    }
}

/// What a shortcut's file name ends with.
pub const SHORTCUT: &str = ".lnk";

/// Makes a shortcut that starts a program with these words.
pub fn make_shortcut(at: &Path, program: &Path, args: &str, about: &str, icon: Option<&Path>) -> std::io::Result<()> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile};
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::core::{HSTRING, Interface};
    unsafe {
        let begun = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let make = || -> windows::core::Result<()> {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            link.SetPath(&HSTRING::from(program))?;
            link.SetArguments(&HSTRING::from(args))?;
            link.SetDescription(&HSTRING::from(about))?;
            if let Some(f) = program.parent() {
                link.SetWorkingDirectory(&HSTRING::from(f))?;
            }
            if let Some(i) = icon {
                link.SetIconLocation(&HSTRING::from(i), 0)?;
            }
            link.cast::<IPersistFile>()?.Save(&HSTRING::from(at), true)
        };
        let made = make();
        if begun {
            CoUninitialize();
        }
        made.map_err(std::io::Error::from)
    }
}

/// The key held down on the number pad, 0 to 9. The window library doesn't tell them from the ones above
/// the letters.
pub fn number_pad() -> Option<u8> {
    (0..10u8).find(|n| unsafe { GetAsyncKeyState(i32::from(VK_NUMPAD0) + i32::from(*n)) } < 0)
}

/// What stands on the player's own keyboard where an American one has this letter.
pub fn sign_on(letter: char) -> Option<char> {
    // The keys' places, which are the same on every keyboard.
    const ROWS: [(u32, &str); 3] = [(0x10, "QWERTYUIOP"), (0x1e, "ASDFGHJKL"), (0x2c, "ZXCVBNM")];
    let place = ROWS.iter().find_map(|(first, row)| row.find(letter.to_ascii_uppercase()).map(|n| first + n as u32))?;
    let sign = unsafe { MapVirtualKeyW(MapVirtualKeyW(place, MAPVK_VSC_TO_VK), MAPVK_VK_TO_CHAR) };
    // The highest bit marks a key that only adds an accent to the next one.
    char::from_u32(sign & 0xffff).filter(|c| !c.is_control())
}

/// For a failure before the launcher has a window to say it in.
pub fn message_box(title: &str, text: &str) {
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide(title).as_ptr(), MB_OK | MB_ICONERROR | MB_SETFOREGROUND) };
}

/// The same with a question at its end. Whether the answer is yes.
pub fn ask(title: &str, text: &str) -> bool {
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide(title).as_ptr(), MB_YESNO | MB_ICONERROR | MB_SETFOREGROUND) == IDYES }
}

/// Which Windows this is, such as 10.0.19045.
pub fn system_version() -> String {
    let of = wide(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let build = unsafe { registry_text(HKEY_LOCAL_MACHINE, &of, "CurrentBuildNumber") };
    format!("10.0.{}", build.unwrap_or_default())
}

/// A window that is never shown, to draw into (`graphics.rs` of the launcher).
pub struct Unseen(HWND);

impl Unseen {
    pub fn new(width: i32, height: i32) -> Option<Unseen> {
        // Every program has this class of window, which does nothing by itself.
        let w = unsafe {
            CreateWindowExW(0, wide("STATIC").as_ptr(), std::ptr::null(), WS_POPUP, 0, 0, width, height, std::ptr::null_mut(), std::ptr::null_mut(), GetModuleHandleW(std::ptr::null()), std::ptr::null())
        };
        (!w.is_null()).then_some(Unseen(w))
    }

    pub fn raw(&self) -> isize {
        self.0 as isize
    }
}

impl Drop for Unseen {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.0) };
    }
}

/// The launcher's own window, for the few things the window library doesn't do.
pub struct Window(HWND);

/// The one launcher for its folders. The system gives the place free when the program ends, however it
/// ends.
pub struct First {
    again: HANDLE,
}

/// What this program holds that place with.
static PLACE: AtomicPtr<core::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());

/// Gives the place free for another one before this one ends, wherever it is stuck.
pub fn leave_place() {
    let place = PLACE.swap(std::ptr::null_mut(), Ordering::AcqRel);
    if !place.is_null() {
        unsafe { CloseHandle(place) };
    }
}

// A handle may be used from any thread.
unsafe impl Send for First {}
unsafe impl Sync for First {}

/// Takes that place under a name. If there is one already, that one is asked to show itself.
pub fn be_first(name: &str) -> Option<First> {
    unsafe {
        let again = CreateEventW(std::ptr::null(), 0, 0, wide(format!("Local\\{name}-again")).as_ptr());
        let place = CreateMutexW(std::ptr::null(), 0, wide(format!("Local\\{name}")).as_ptr());
        if place.is_null() || GetLastError() != ERROR_ALREADY_EXISTS {
            PLACE.store(place, Ordering::Release);
            return Some(First { again });
        }
        // The player's click was for this one, which passes on the right to come to the front.
        AllowSetForegroundWindow(ASFW_ANY);
        SetEvent(again);
        CloseHandle(again);
        CloseHandle(place);
        None
    }
}

impl First {
    /// Gives the place free for another one before this one ends.
    pub fn leave(&self) {
        leave_place();
    }

    /// Waits until the launcher is opened again.
    pub fn opened_again(&self) -> bool {
        unsafe { WaitForSingleObject(self.again, INFINITE) == WAIT_OBJECT_0 }
    }
}

impl Window {
    pub fn from_raw(handle: isize) -> Window {
        Window(handle as HWND)
    }

    /// The program's own icon, for the title bar and the taskbar each in the size it is shown in.
    pub fn use_program_icon(&self) {
        // The build gives the icon this number.
        const ICON: *const u16 = std::ptr::without_provenance(1);
        for (which, size) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
            unsafe {
                let points = GetSystemMetricsForDpi(size, GetDpiForWindow(self.0));
                let icon = LoadImageW(GetModuleHandleW(std::ptr::null()), ICON, IMAGE_ICON, points, points, 0);
                if !icon.is_null() {
                    SendMessageW(self.0, WM_SETICON, which as usize, icon as isize);
                }
            }
        }
    }

    /// Windows 11 draws the title bar in the launcher's own colours. Windows 10 ignores it.
    pub fn colour_title_bar(&self, ground: [u8; 3], text: [u8; 3]) {
        for (what, [r, g, b]) in [(DWMWA_CAPTION_COLOR, ground), (DWMWA_TEXT_COLOR, text)] {
            let colour = u32::from_le_bytes([r, g, b, 0]);
            unsafe { DwmSetWindowAttribute(self.0, what as u32, (&raw const colour).cast(), 4) };
        }
    }

    /// Minimizes the window or brings it back, without taking the focus from anybody (test runs).
    pub fn show_quietly(&self, there: bool) {
        unsafe { ShowWindowAsync(self.0, if there { SW_SHOWNOACTIVATE } else { SW_SHOWMINNOACTIVE }) };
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
        assert!(show_file(Path::new(r"C:\no such folder\game.log"), true).is_err());
        assert_eq!(marked(Path::new("C:/My Games, all/a b\\game.log")), OsString::from(r#"/select,"C:\My Games, all\a b\game.log""#));
        let m = monitors();
        assert!(m.is_empty() || (m[0].main && m.iter().filter(|m| m.main).count() == 1 && m.iter().all(|m| !m.modes.is_empty() && !m.name.is_empty())), "{m:?}");
        assert!(sound_devices().iter().all(|(id, name)| id.starts_with("{0.0.0.00000000}.{") && !name.is_empty()));
    }
}
