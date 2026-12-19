//! A port for tests: a program that does nothing a player could see. It stays for as many seconds as
//! `stay.txt` beside it says, and ends with the code `end.txt` says.

fn main() {
    let folder = std::env::current_exe().ok().and_then(|p| p.parent().map(std::path::PathBuf::from)).unwrap_or_default();
    let number = |name: &str| std::fs::read_to_string(folder.join(name)).ok().and_then(|t| t.trim().parse::<f64>().ok()).unwrap_or(0.0);
    std::thread::sleep(std::time::Duration::from_secs_f64(number("stay.txt").clamp(0.0, 600.0)));
    std::process::exit(number("end.txt") as i32);
}
