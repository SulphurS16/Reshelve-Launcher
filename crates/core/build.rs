//! Puts the name, the catalog, its art and the languages into the program, so a new port or a new
//! language is a new file and one line in a list, not new code.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Branding {
    name: String,
    id: String,
    repository: String,
    update_key: String,
    discord_app: String,
    old_ids: Vec<String>,
}

#[derive(serde::Deserialize)]
struct Ports {
    ports: Vec<String>,
}

fn read(path: &Path) -> String {
    println!("cargo:rerun-if-changed={}", path.display());
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn files(folder: &Path, ending: &str) -> Vec<PathBuf> {
    println!("cargo:rerun-if-changed={}", folder.display());
    let mut found: Vec<PathBuf> =
        std::fs::read_dir(folder).unwrap_or_else(|e| panic!("{}: {e}", folder.display())).map(|e| e.unwrap().path()).filter(|p| p.to_string_lossy().ends_with(ending)).collect();
    found.sort();
    found
}

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let root = PathBuf::from(root.to_string_lossy().trim_start_matches(r"\\?\"));
    let b: Branding = toml::from_str(&read(&root.join("branding.toml"))).expect("branding.toml");
    assert!(!b.name.trim().is_empty(), "branding.toml: the name is empty");
    assert!(!b.id.is_empty() && b.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'), "branding.toml: id has letters, digits and hyphens only");

    let mut out = String::new();
    let mut w = |line: String| writeln!(out, "{line}").unwrap();
    w(format!("pub const NAME: &str = {:?};", b.name));
    w(format!("pub const ID: &str = {:?};", b.id));
    w(format!("pub const REPOSITORY: &str = {:?};", b.repository));
    w(format!("pub const UPDATE_KEY: &str = {:?};", b.update_key));
    w(format!("pub const DISCORD_APP: &str = {:?};", b.discord_app));
    w(format!("pub const OLD_IDS: &[&str] = &{:?};", b.old_ids));

    let ports: Ports = toml::from_str(&read(&root.join("catalog/ports.toml"))).expect("catalog/ports.toml");
    // Its name, its entry and its pictures.
    w("type Entry = (&'static str, &'static str, &'static [(&'static str, &'static [u8])]);".into());
    w("pub(crate) const PORTS: &[Entry] = &[".into());
    for id in &ports.ports {
        let folder = root.join("catalog").join(id);
        read(&folder.join("port.toml"));
        w(format!("    ({id:?}, include_str!({:?}), &[", folder.join("port.toml")));
        for art in files(&folder, "").iter().filter(|p| p.extension().is_some_and(|e| e == "png" || e == "jpg")) {
            println!("cargo:rerun-if-changed={}", art.display());
            w(format!("        ({:?}, include_bytes!({art:?})),", art.file_name().unwrap().to_str().unwrap()));
        }
        w("    ]),".into());
    }
    w("];".into());

    // Every text in the other languages. English the program has by itself.
    w("pub(crate) const WORDS: &[(&str, &str)] = &[".into());
    for f in files(&root.join("i18n"), ".txt") {
        read(&f);
        let code = f.file_stem().unwrap().to_str().unwrap();
        if !["en", "launcher"].contains(&code) {
            w(format!("    ({code:?}, include_str!({f:?})),"));
        }
    }
    w("];".into());

    let to = Path::new(&std::env::var("OUT_DIR").unwrap()).join("made.rs");
    std::fs::write(to, out).unwrap();
}
