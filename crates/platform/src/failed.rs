//! What Windows has written down about a program that failed. One that its graphics driver ends, or that has used up
//! its stack, has no time for a last word of its own. Windows notes which part of it failed, some seconds later.

use windows_sys::Win32::System::EventLog::{EVT_HANDLE, EvtClose, EvtNext, EvtQuery, EvtQueryChannelPath, EvtQueryReverseDirection, EvtRender, EvtRenderEventXml};

use super::wide;

/// How far back it is looked, in milliseconds.
const LATELY: u32 = 180_000;

/// What Windows says of the program with this number: names of its parts and places in them, never the folders they
/// are in.
pub fn failed(process: u32) -> Vec<String> {
    let lately = |log: &str, who: &str, number: u32, most: usize| {
        let which = format!("*[System[Provider[@Name='{who}'] and EventID={number} and TimeCreated[timediff(@SystemTime) <= {LATELY}]]]");
        events(log, &which, most)
    };
    let own = lately("Application", "Application Error", 1000, 8).iter().find_map(|e| where_it_failed(e, process));
    let set_back = lately("System", "Display", 4101, 1);
    own.into_iter().chain(set_back.iter().map(|e| format!("it set the graphics driver {} back", values(e).first().map_or("", String::as_str)))).collect()
}

/// The values of an event in their order. Windows 10 gives them without their names.
fn values(event: &str) -> Vec<String> {
    let of = |part: &str| Some(part.split_once('>')?.1.split_once('<')?.0.to_owned());
    event.split("<Data").skip(1).filter_map(of).collect()
}

fn where_it_failed(event: &str, process: u32) -> Option<String> {
    let v = values(event);
    let number = |i: usize| u64::from_str_radix(v.get(i)?.trim().trim_start_matches("0x"), 16).ok();
    if number(8)? != u64::from(process) {
        return None;
    }
    let part = v.get(3)?.rsplit(['\\', '/']).next()?;
    Some(format!("it failed in {part} {} at {:#x}, with {:#x}", v.get(4)?, number(7)?, number(6)?))
}

/// The newest events of one of Windows' logs that fit, as it writes them.
fn events(log: &str, which: &str, most: usize) -> Vec<String> {
    struct Held(EVT_HANDLE);
    impl Drop for Held {
        fn drop(&mut self) {
            unsafe { EvtClose(self.0) };
        }
    }
    let (log, which, mut all) = (wide(log), wide(which), Vec::new());
    // The buffers are as large as Windows is told, and what it opens is closed again.
    let found = Held(unsafe { EvtQuery(0, log.as_ptr(), which.as_ptr(), EvtQueryChannelPath | EvtQueryReverseDirection) });
    if found.0 == 0 {
        return all;
    }
    let (mut one, mut got) = (0, 0);
    while all.len() < most && unsafe { EvtNext(found.0, 1, &mut one, 1000, 0, &mut got) } != 0 {
        let event = Held(one);
        let (mut used, mut parts) = (0, 0);
        unsafe { EvtRender(0, event.0, EvtRenderEventXml, 0, std::ptr::null_mut(), &mut used, &mut parts) };
        let mut text = vec![0u16; used as usize / 2 + 1];
        if used > 0 && unsafe { EvtRender(0, event.0, EvtRenderEventXml, 2 * text.len() as u32, text.as_mut_ptr().cast(), &mut used, &mut parts) } != 0 {
            all.push(String::from_utf16_lossy(&text).trim_end_matches('\0').to_owned());
        }
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failure_is_told_without_its_folders() {
        let named = r#"<Event><EventData><Data Name="AppName">game.exe</Data><Data Name="AppVersion">0.1.0.0</Data><Data Name="AppTimeStamp">6b27</Data><Data Name="ModuleName">C:\Users\somebody\driver64.dll</Data><Data Name="ModuleVersion">26.20.31.5</Data><Data Name="ModuleTimeStamp">69</Data><Data Name="ExceptionCode">c0000409</Data><Data Name="FaultingOffset">00000000007e4613</Data><Data Name="ProcessId">0x426c</Data><Data Name="ProcessCreationTime">0x1</Data><Data Name="AppPath">C:\Users\somebody\game.exe</Data></EventData></Event>"#;
        // As Windows 10 has it, where the program's number has no sign before it.
        let bare = named.replace(r#"<Data Name="AppName">"#, "<Data>").replace(r#"Name="ProcessId">0x"#, ">");
        for e in [named, &bare] {
            assert_eq!(where_it_failed(e, 0x426c).as_deref(), Some("it failed in driver64.dll 26.20.31.5 at 0x7e4613, with 0xc0000409"));
            assert_eq!(where_it_failed(e, 0x426d), None);
        }
        assert_eq!(where_it_failed("<Event/>", 1), None);
    }

    /// What Windows really writes down, of this program started once more, which ends as a driver or a used-up stack
    /// ends a game. It takes some seconds.
    #[test]
    #[ignore = "takes a Windows that keeps such a list"]
    fn windows_tells_of_a_program_that_failed() {
        if std::env::var_os("LAUNCHER_ENDS_ITSELF").is_some() {
            std::process::abort();
        }
        let mut c = std::process::Command::new(std::env::current_exe().unwrap()).args(["--ignored", "windows_tells"]).env("LAUNCHER_ENDS_ITSELF", "1").spawn().unwrap();
        let (id, code) = (c.id(), c.wait().unwrap().code().unwrap() as u32);
        let until = std::time::Instant::now() + std::time::Duration::from_secs(15);
        let mut said = failed(id);
        while said.is_empty() && std::time::Instant::now() < until {
            std::thread::sleep(std::time::Duration::from_millis(500));
            said = failed(id);
        }
        println!("{code:#x} {said:?}");
        assert!(code == 0xc000_0409 && said[0].contains("with 0xc0000409"));
    }
}
