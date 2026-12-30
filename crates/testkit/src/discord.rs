//! A stand-in for the Discord program: it takes what the launcher says on a line of its own, and writes it down,
//! a line for each. Only on Windows, as the runs are.

use std::io::Write;
use std::path::Path;

/// Starts it. The name of its line, but for the digit at its end.
pub fn start(log: &Path) -> std::io::Result<String> {
    // Several runs go on at the same time.
    let sum = log.to_string_lossy().bytes().fold(7u64, |a, b| a.wrapping_mul(31) ^ u64::from(b));
    let name = format!("reshelve-test-{sum:x}-");
    let mut log = std::fs::File::create(log)?;
    writeln!(log, "{}", if cfg!(windows) { "ready" } else { "only on Windows" })?;
    #[cfg(windows)]
    {
        let at = format!("{name}0");
        std::thread::spawn(move || {
            while let Some(mut line) = listen(&at) {
                _ = serve(&mut line, &mut log);
                _ = writeln!(log, "gone");
            }
        });
    }
    Ok(name)
}

#[cfg(windows)]
fn listen(name: &str) -> Option<std::fs::File> {
    use std::os::windows::io::FromRawHandle;
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
    use windows_sys::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE, PIPE_WAIT};
    let path: Vec<u16> = format!(r"\\.\pipe\{name}").encode_utf16().chain([0]).collect();
    unsafe {
        let h = CreateNamedPipeW(path.as_ptr(), PIPE_ACCESS_DUPLEX, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT, 4, 65536, 65536, 0, std::ptr::null());
        if h == INVALID_HANDLE_VALUE {
            return None;
        }
        // Somebody may have come between the two calls, which counts as well.
        ConnectNamedPipe(h, std::ptr::null_mut());
        Some(std::fs::File::from_raw_handle(h))
    }
}

#[cfg(windows)]
fn serve(line: &mut std::fs::File, log: &mut std::fs::File) -> std::io::Result<()> {
    use std::io::Read;
    loop {
        let mut head = [0; 8];
        line.read_exact(&mut head)?;
        let number = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
        let mut words = vec![0; number(4) as usize];
        line.read_exact(&mut words)?;
        let words: serde_json::Value = serde_json::from_slice(&words).unwrap_or_default();
        let mut say = |what: u32, text: &str| line.write_all(&[&what.to_le_bytes()[..], &(text.len() as u32).to_le_bytes(), text.as_bytes()].concat());
        match number(0) {
            0 => {
                writeln!(log, "hello from {}", words["client_id"])?;
                say(1, r#"{"cmd":"DISPATCH","evt":"READY","data":{"v":1}}"#)?;
                say(3, r#"{"are you":"there"}"#)?;
            }
            1 => {
                let a = &words["args"]["activity"];
                let word = |v: &serde_json::Value| v.as_str().unwrap_or("-").to_owned();
                // The large picture, and the small one in its corner where there is one.
                let picture = |size: &str| Some(format!("{} ({})", a["assets"][format!("{size}_image")].as_str()?, word(&a["assets"][format!("{size}_text")])));
                let pictures = [picture("large"), picture("small")].into_iter().flatten().collect::<Vec<_>>().join(" with ");
                writeln!(log, "shows {} | {} | {pictures} | since {}", word(&a["details"]), word(&a["state"]), !a["timestamps"].is_null())?;
                say(1, r#"{"cmd":"SET_ACTIVITY","data":{}}"#)?;
            }
            n => writeln!(log, "answer {n} {words}")?,
        }
    }
}
