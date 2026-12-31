//! What happens when the program crashes, such as inside a graphics driver. Windows alone would only end it.

use std::ffi::OsStr;
use std::fmt::Write as _;
use std::os::windows::io::{AsRawHandle, IntoRawHandle};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Storage::FileSystem::WriteFile;
use windows_sys::Win32::System::Diagnostics::Debug::{
    CONTEXT, CONTEXT_FULL_AMD64, EXCEPTION_POINTERS, GetThreadContext, ReadProcessMemory, RtlLookupFunctionEntry, RtlVirtualUnwind, SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SEM_NOOPENFILEERRORBOX, SetErrorMode, SetUnhandledExceptionFilter, UNW_FLAG_NHANDLER,
};
use windows_sys::Win32::System::LibraryLoader::{GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW, GetModuleHandleExW};
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CreateProcessW, GetCurrentProcess, GetCurrentThreadId, OpenThread, PROCESS_INFORMATION, ResumeThread, STARTUPINFOW, SetThreadStackGuarantee, SuspendThread, THREAD_GET_CONTEXT, THREAD_SUSPEND_RESUME, TerminateProcess,
};

use super::wide;

/// All of it is got ready before: in a program that has crashed as little as possible is still done.
struct Plan {
    notes: Vec<(HANDLE, String)>,
    /// The program that is started then and its words, once as it is and once for when `QUIETLY` is set. And what this
    /// one ends with, which tells that another one took over.
    next: Option<(Vec<u16>, [Vec<u16>; 2], u32)>,
}

static PLAN: AtomicPtr<Plan> = AtomicPtr::new(std::ptr::null_mut());
/// Set while nobody looks at the window. What is started after a crash then has other words.
static QUIETLY: AtomicBool = AtomicBool::new(false);

pub fn when_crashed_quietly(on: bool) {
    QUIETLY.store(on, Ordering::Relaxed);
}

/// Gets ready for a crash. Each of the `notes` gets its line then, with `{time}` in seconds since 1970 and `{what}` filled
/// in, and at the very end those with `{calls}`, which is what called what there. `next`: a program that is started then,
/// with one of the two lists of words, and what this one ends with.
pub fn when_crashed(notes: Vec<(std::fs::File, String)>, next: Option<(&Path, [Vec<std::ffi::OsString>; 2], u32)>) {
    let notes = notes.into_iter().map(|(f, line)| (f.into_raw_handle() as HANDLE, line)).collect();
    let next = next.map(|(program, words, code)| (wide(program), words.map(|w| command_line(program, &w)), code));
    PLAN.store(Box::into_raw(Box::new(Plan { notes, next })), Ordering::Release);
    // Where a crash is because a thread's stack is full, there has to be room for all this.
    let mut room = 64 << 10;
    unsafe {
        SetThreadStackGuarantee(&mut room);
        SetUnhandledExceptionFilter(Some(crashed));
    }
}

/// Leaves a crash to Windows again, as on the way out, where a driver may still have one and nobody needs to come back.
pub fn when_crashed_nothing() {
    PLAN.store(std::ptr::null_mut(), Ordering::Release);
}

/// The same for a program that only says so where its words go, and that nobody is to hear of otherwise.
pub fn when_crashed_say(lines: &[&str]) {
    unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX) };
    let notes = lines.iter().map(|l| (std::io::stdout().as_raw_handle() as HANDLE, (*l).to_owned())).collect();
    let plan = Plan { notes, next: None };
    PLAN.store(Box::into_raw(Box::new(plan)), Ordering::Release);
    unsafe { SetUnhandledExceptionFilter(Some(crashed)) };
}

/// Ends this program on the spot, whatever its other threads are at.
pub fn end_now(code: u32) -> ! {
    unsafe { TerminateProcess(GetCurrentProcess(), code) };
    std::process::abort()
}

/// The words of a program in one line, in the way programs take them apart again.
fn command_line(program: &Path, words: &[std::ffi::OsString]) -> Vec<u16> {
    let quoted = |w: &OsStr| {
        // Paths and the launcher's own words have no quotes in them, but a path may end with a backslash.
        let w = w.to_string_lossy();
        let more = w.len() - w.trim_end_matches('\\').len();
        format!("\"{w}{}\"", "\\".repeat(more))
    };
    let all: Vec<String> = std::iter::once(program.as_os_str()).chain(words.iter().map(|w| w.as_os_str())).map(quoted).collect();
    wide(all.join(" "))
}

/// This thread's number, for `where_is`.
pub fn this_thread() -> u32 {
    unsafe { GetCurrentThreadId() }
}

/// How far back it is told what called what.
const CALLS: usize = 14;

/// A thread's registers. Windows wants them to lie so.
#[repr(C, align(16))]
struct Registers(CONTEXT);

/// Where a thread of this program is just now and what called that, for one that doesn't go on.
pub fn where_is(thread: u32) -> String {
    let (give, taken) = std::sync::mpsc::channel();
    std::thread::spawn(move || unsafe {
        let h = OpenThread(THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT, 0, thread);
        if h.is_null() {
            return;
        }
        let mut at = Registers(std::mem::zeroed());
        at.0.ContextFlags = CONTEXT_FULL_AMD64;
        let mut all = [0; CALLS];
        // While it is held nothing may be asked for that it could have in its hands, such as memory or a file's name.
        SuspendThread(h);
        if GetThreadContext(h, &mut at.0) != 0 {
            calls(&at.0, &mut all);
        }
        ResumeThread(h);
        _ = give.send(all);
    });
    // If it had something in its hands after all, there is no answer.
    let Ok(all) = taken.recv_timeout(std::time::Duration::from_secs(2)) else { return String::new() };
    let mut words = Words::new();
    write_calls(&all, &mut words);
    words.text().to_owned()
}

/// Follows the calls back from a place.
unsafe fn calls(from: &CONTEXT, all: &mut [usize]) {
    let mut lies = Registers(*from);
    let at = &mut lies.0;
    for one in all {
        *one = at.Rip as usize;
        if at.Rip == 0 {
            return;
        }
        unsafe {
            let mut base = 0;
            let entry = RtlLookupFunctionEntry(at.Rip, &mut base, std::ptr::null_mut());
            if entry.is_null() {
                // A function that calls nothing itself has the way back on top. After a jump into nowhere it is there too.
                let mut back = 0u64;
                if ReadProcessMemory(GetCurrentProcess(), at.Rsp as *const _, (&raw mut back).cast(), 8, std::ptr::null_mut()) == 0 {
                    return;
                }
                (at.Rip, at.Rsp) = (back, at.Rsp + 8);
            } else {
                let (mut data, mut frame) = (std::ptr::null_mut(), 0);
                RtlVirtualUnwind(UNW_FLAG_NHANDLER, base, at.Rip, entry, at, &mut data, &mut frame, std::ptr::null_mut());
            }
        }
    }
}

fn write_calls(all: &[usize], words: &mut Words) {
    for (n, at) in all.iter().take_while(|a| **a != 0).enumerate() {
        _ = words.write_str(if n > 0 { " < " } else { "" });
        write_place(*at, words);
    }
}

/// A place in the program's memory as the file it is from and how far into it that is.
fn write_place(at: usize, words: &mut Words) {
    let mut module = std::ptr::null_mut();
    if unsafe { GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, at as *const u16, &mut module) } == 0 {
        _ = write!(words, "{at:x}");
        return;
    }
    let mut path = [0u16; 512];
    let long = unsafe { GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32) } as usize;
    // Only the file's own name: the folder may be the player's.
    let name = path[..long.min(path.len())].rsplit(|c| *c == u16::from(b'\\')).next().unwrap_or_default();
    for c in name {
        _ = words.write_char(char::from_u32(u32::from(*c)).unwrap_or('?'));
    }
    _ = write!(words, "+{:x}", at - module as usize);
}

/// Words put together without asking for memory.
struct Words {
    text: [u8; 1024],
    long: usize,
}

impl std::fmt::Write for Words {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        let n = s.len().min(self.text.len() - self.long);
        self.text[self.long..self.long + n].copy_from_slice(&s.as_bytes()[..n]);
        self.long += n;
        Ok(())
    }
}

impl Words {
    fn new() -> Words {
        Words { text: [0; 1024], long: 0 }
    }

    fn text(&self) -> &str {
        std::str::from_utf8(&self.text[..self.long]).unwrap_or("?")
    }
}

/// Writes one of the lines, with what is known filled in.
unsafe fn note(file: HANDLE, line: &str, time: u64, what: &str, called: &str) {
    let mut words = Words::new();
    for part in line.split_inclusive('}') {
        _ = match part.split_once('{') {
            Some((before, "time}")) => write!(words, "{before}{time}"),
            Some((before, "what}")) => write!(words, "{before}{what}"),
            Some((before, "calls}")) => write!(words, "{before}{called}"),
            _ => words.write_str(part),
        };
    }
    // Its end is there even where all of it didn't fit.
    let long = words.long.min(words.text.len() - 1);
    words.text[long] = b'\n';
    let mut n = 0;
    unsafe { WriteFile(file, words.text.as_ptr(), long as u32 + 1, &mut n, std::ptr::null_mut()) };
}

unsafe extern "system" fn crashed(about: *const EXCEPTION_POINTERS) -> i32 {
    /// Has the next one who is asked look for what to do.
    const GO_ON: i32 = 0;
    static ONCE: AtomicBool = AtomicBool::new(false);
    let plan = PLAN.load(Ordering::Acquire);
    if plan.is_null() || ONCE.swap(true, Ordering::AcqRel) {
        return GO_ON;
    }
    unsafe {
        let plan = &*plan;
        let record = &*(*about).ExceptionRecord;
        let code = record.ExceptionCode as u32;
        let mut what = Words::new();
        _ = write!(what, "{code:08x} in ");
        write_place(record.ExceptionAddress as usize, &mut what);
        let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        for (file, line) in plan.notes.iter().filter(|(_, l)| !l.contains("{calls}")) {
            note(*file, line, time, what.text(), "");
        }
        if let Some((program, words, _)) = &plan.next {
            let words = &words[usize::from(QUIETLY.load(Ordering::Relaxed))];
            let how = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..std::mem::zeroed() };
            let mut started: PROCESS_INFORMATION = std::mem::zeroed();
            // It mustn't wait for this one, which may be stuck where Windows can't end it.
            super::leave_place();
            // Windows may write into the words. Nobody reads them after this.
            CreateProcessW(program.as_ptr(), words.as_ptr().cast_mut(), std::ptr::null(), std::ptr::null(), 0, CREATE_NO_WINDOW, std::ptr::null(), std::ptr::null(), &how, &mut started);
            windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(started.dwProcessId);
        }
        // At the very end, as what lies on the stack may be broken too, and following it may crash once more.
        let (mut back, mut called) = ([0; CALLS], Words::new());
        calls(&*(*about).ContextRecord, &mut back);
        write_calls(&back[1..], &mut called);
        for (file, line) in plan.notes.iter().filter(|(_, l)| l.contains("{calls}")) {
            note(*file, line, time, what.text(), called.text());
        }
        TerminateProcess(GetCurrentProcess(), plan.next.as_ref().map_or(code, |(_, _, c)| *c));
    }
    GO_ON
}
