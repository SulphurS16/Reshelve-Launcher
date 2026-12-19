//! Stands in for the C compiler and archiver of another system while the launcher's own code is
//! checked for it (`scripts/check-systems.sh`). Nothing is linked then, so empty files are enough.

fn main() {
    let all: Vec<String> = std::env::args().skip(1).collect();
    if all.iter().any(|a| a == "-E") {
        // What the build asks a compiler to find out which one it is.
        println!("clang");
        return;
    }
    let after = |flag: &str| all.iter().position(|a| a == flag).and_then(|i| all.get(i + 1));
    let out = after("-o").or_else(|| all.iter().find(|a| a.ends_with(".a")));
    if let Some(o) = out {
        _ = std::fs::write(o, b"");
    }
}
