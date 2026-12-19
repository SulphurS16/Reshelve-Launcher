//! A port for tests: a program that does nothing a player could see. It stays for as many seconds as
//! `stay.txt` beside it says, and ends with the code `end.txt` says. Before that it writes what
//! `does.txt` says into its player folder, as a game writes its settings, a line `file | words // more words`
//! for each, and how it was started into `started.txt` there.

fn main() {
    let folder = std::env::current_exe().ok().and_then(|p| p.parent().map(std::path::PathBuf::from)).unwrap_or_default();
    let number = |name: &str| std::fs::read_to_string(folder.join(name)).ok().and_then(|t| t.trim().parse::<f64>().ok()).unwrap_or(0.0);
    let player = std::env::var_os("APPDATA").map(|a| std::path::PathBuf::from(a).join("Testport")).unwrap_or_else(|| folder.clone());
    _ = std::fs::create_dir_all(&player);
    let args: Vec<String> = std::env::args().skip(1).collect();
    _ = std::fs::write(player.join("started.txt"), format!("with [{}] quiet {}", args.join(" "), std::env::var("TESTPORT_QUIET").unwrap_or_default()));
    std::thread::sleep(std::time::Duration::from_secs_f64(number("stay.txt").clamp(0.0, 600.0)));
    for line in std::fs::read_to_string(folder.join("does.txt")).unwrap_or_default().lines() {
        if let Some((file, words)) = line.split_once(" | ") {
            let to = player.join(file);
            _ = to.parent().map(std::fs::create_dir_all);
            _ = std::fs::write(to, words.replace(" // ", "\n"));
        }
    }
    std::process::exit(number("end.txt") as i32);
}
