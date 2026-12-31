//! A graphics driver that doesn't work, without changing anything on this PC. The program is started the way a
//! debugger starts one. When Windows loads the card's driver into it, or into a program it starts, the driver's first
//! function is changed in that program's memory, so that it crashes, never answers or says no. Then the program is let
//! go, and all that follows is as it would be on a PC with such a driver.
//!
//! ```text
//! launcher-test broken <how> <where> <program> [its words]
//! ```
//!
//! `how`: `crash`, `hang`, `refuse`, `dies` (ends without a word) or `overflow`. `where`: `try` (only in the programs the
//! first one starts, as the launcher does to try a card), `window` (only in the first one), `both`, or `all` (Windows'
//! own drawing too, so nothing is left).

use std::collections::BTreeMap;
use std::path::PathBuf;

use windows_sys::Win32::Foundation::{CloseHandle, DBG_CONTINUE, DBG_EXCEPTION_NOT_HANDLED, EXCEPTION_BREAKPOINT, HANDLE};
use windows_sys::Win32::Storage::FileSystem::GetFinalPathNameByHandleW;
use windows_sys::Win32::System::Diagnostics::Debug::{
    CREATE_PROCESS_DEBUG_EVENT, ContinueDebugEvent, DEBUG_EVENT, DebugActiveProcessStop, DebugSetProcessKillOnExit, EXCEPTION_DEBUG_EVENT, EXIT_PROCESS_DEBUG_EVENT, FlushInstructionCache, LOAD_DLL_DEBUG_EVENT, ReadProcessMemory, WaitForDebugEvent,
    WriteProcessMemory,
};
use windows_sys::Win32::System::Threading::{CreateProcessW, DEBUG_PROCESS, GetExitCodeProcess, INFINITE, PROCESS_INFORMATION, STARTUPINFOW, WaitForSingleObject};

/// The function of a driver that Windows calls first.
const FIRST: &str = "OpenAdapter12";

fn code(how: &str) -> Option<&'static [u8]> {
    Some(match how {
        // xor eax, eax; mov [rax], eax
        "crash" => &[0x31, 0xc0, 0x89, 0x00],
        // jmp to itself
        "hang" => &[0xeb, 0xfe],
        // mov eax, E_FAIL; ret
        "refuse" => &[0xb8, 0x05, 0x40, 0x00, 0x80, 0xc3],
        // mov ecx, 7; int 29h
        "dies" => &[0xb9, 0x07, 0x00, 0x00, 0x00, 0xcd, 0x29],
        // call itself
        "overflow" => &[0xe8, 0xfb, 0xff, 0xff, 0xff],
        _ => return None,
    })
}

/// Another program's memory.
struct Memory(HANDLE);

impl Memory {
    fn bytes(&self, at: usize, long: usize) -> Option<Vec<u8>> {
        let mut out = vec![0u8; long];
        let got = unsafe { ReadProcessMemory(self.0, at as *const _, out.as_mut_ptr().cast(), long, std::ptr::null_mut()) };
        (got != 0).then_some(out)
    }

    fn number(&self, at: usize) -> Option<usize> {
        Some(u32::from_le_bytes(self.bytes(at, 4)?.try_into().ok()?) as usize)
    }

    /// Where a library at `base` has a function.
    fn function(&self, base: usize, name: &str) -> Option<usize> {
        let head = base + self.number(base + 0x3c)?;
        let list = base + self.number(head + 24 + 112)?;
        let (count, functions, names, numbers) = (self.number(list + 24)?, base + self.number(list + 28)?, base + self.number(list + 32)?, base + self.number(list + 36)?);
        for i in 0..count {
            let text = self.bytes(base + self.number(names + 4 * i)?, name.len() + 1)?;
            if text[..name.len()] == *name.as_bytes() && text[name.len()] == 0 {
                let n = u16::from_le_bytes(self.bytes(numbers + 2 * i, 2)?.try_into().ok()?);
                return Some(base + self.number(functions + 4 * usize::from(n))?);
            }
        }
        None
    }

    fn write(&self, at: usize, what: &[u8]) -> bool {
        unsafe { WriteProcessMemory(self.0, at as *const _, what.as_ptr().cast(), what.len(), std::ptr::null_mut()) != 0 && FlushInstructionCache(self.0, at as *const _, what.len()) != 0 }
    }
}

/// Runs the program so, and gives what it ended with.
pub fn run(words: &[String]) -> Result<u32, String> {
    let [how, place, program, more @ ..] = words else { return Err("broken <how> <where> <program> [its words]".into()) };
    let code = code(how).ok_or("how is crash, hang, refuse, dies or overflow")?;
    let (first, others, warp) = match place.as_str() {
        "try" => (false, true, false),
        "window" => (true, false, false),
        "both" => (true, true, false),
        "all" => (true, true, true),
        _ => return Err("where is try, window, both or all".into()),
    };
    let wide = |t: &str| t.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let line = std::iter::once(program).chain(more).map(|w| format!("\"{w}\"")).collect::<Vec<_>>().join(" ");
    let how_shown = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..unsafe { std::mem::zeroed() } };
    let mut main: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    if unsafe { CreateProcessW(std::ptr::null(), wide(&line).as_mut_ptr(), std::ptr::null(), std::ptr::null(), 0, DEBUG_PROCESS, std::ptr::null(), std::ptr::null(), &how_shown, &mut main) } == 0 {
        return Err(format!("{program}: {}", std::io::Error::last_os_error()));
    }
    unsafe { DebugSetProcessKillOnExit(0) };
    println!("{} is the launcher", main.dwProcessId);
    let mut held: BTreeMap<u32, HANDLE> = BTreeMap::new();
    let mut event: DEBUG_EVENT = unsafe { std::mem::zeroed() };
    loop {
        if unsafe { WaitForDebugEvent(&mut event, INFINITE) } == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let id = event.dwProcessId;
        let (mut answer, mut let_go) = (DBG_CONTINUE, false);
        unsafe {
            match event.dwDebugEventCode {
                CREATE_PROCESS_DEBUG_EVENT => {
                    let new = event.u.CreateProcessInfo;
                    CloseHandle(new.hFile);
                    held.insert(id, new.hProcess);
                }
                LOAD_DLL_DEBUG_EVENT => {
                    let library = event.u.LoadDll;
                    let mut path = [0u16; 600];
                    let long = GetFinalPathNameByHandleW(library.hFile, path.as_mut_ptr(), path.len() as u32, 0) as usize;
                    CloseHandle(library.hFile);
                    let path = PathBuf::from(String::from_utf16_lossy(&path[..long.min(path.len())]));
                    let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
                    let driver = path.to_string_lossy().contains("DriverStore") || warp && name == "d3d10warp.dll";
                    let wanted = if id == main.dwProcessId { first } else { others };
                    let memory = Memory(held.get(&id).copied().unwrap_or_default());
                    if let Some(at) = Some(library.lpBaseOfDll as usize).filter(|_| driver).and_then(|base| memory.function(base, FIRST)) {
                        println!("{id} loads {name}{}", if !wanted { "" } else if memory.write(at, code) { ", which is broken now" } else { ", which can't be changed" });
                        // The last one is let go once it is broken. With Windows' own drawing there is more to come.
                        let_go = wanted && !warp;
                    }
                }
                EXCEPTION_DEBUG_EVENT => {
                    // Each program stops once at its start for a debugger. Everything else is its own affair.
                    if event.u.Exception.ExceptionRecord.ExceptionCode != EXCEPTION_BREAKPOINT {
                        answer = DBG_EXCEPTION_NOT_HANDLED;
                    }
                }
                EXIT_PROCESS_DEBUG_EVENT => {
                    println!("{id} ends with {:x}", event.u.ExitProcess.dwExitCode);
                    held.remove(&id);
                }
                _ => {}
            }
            ContinueDebugEvent(event.dwProcessId, event.dwThreadId, answer);
            if let_go {
                DebugActiveProcessStop(id);
                held.remove(&id);
            }
        }
        if held.is_empty() {
            break;
        }
    }
    let mut ended = 0;
    unsafe {
        WaitForSingleObject(main.hProcess, INFINITE);
        GetExitCodeProcess(main.hProcess, &mut ended);
    }
    println!("the launcher ended with {ended:x}");
    Ok(ended)
}
