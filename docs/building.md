# Building from source

[Back to the main page](../README.md)

No game files, game code or keys are in the sources or needed to build them.

## Tools
- Rust 1.96.0, target `x86_64-pc-windows-msvc`. For a compile check of the other systems also
  `x86_64-unknown-linux-gnu` and `aarch64-apple-darwin`.
- Visual Studio 2022 Build Tools 17.14 (MSVC 14.44, Windows SDK 10.0.26100).
- CMake 4.4.3, for SDL 3.4.22, whose source comes with the library `sdl3-src`. Where CMake isn't on the path,
  its program goes into the variable `CMAKE`.
- cargo-deny 0.22.3 checks what the libraries may bring along (`cargo-deny check`, rules in `deny.toml`),
  cargo-about 0.9.3 writes their license texts for a release (`about.toml`).

## A development build
```powershell
$env:CARGO_HOME = "$PWD\local\cargo-home"
cargo build -p launcher
target\debug\launcher.exe --test local\try
```
It has the scripted runs in it and only starts inside a test folder, here `local\try`. Everything it installs,
writes or looks for is in there, so it can't touch your own games, saves and settings.

## Scripted runs
```powershell
cargo build -p launcher -p launcher-testkit
target\debug\launcher-test.exe run scripts\runs\library.run
```
They click through the real window, behind the other windows and without the mouse, up to six at once. Their
pictures and logs land in `local\runs`. What a script can say is at the top of `crates/app/src/driver.rs` and
`crates/testkit/src/main.rs`. Most run against a stand-in for GitHub. Some want things that aren't in the
repository, such as a port's release in `local/downloads/ports`, the finished packages of all ports or a
player's folder in `local/samples`, and say so.

`launcher-test broken crash both <program> --test <folder> --behind` starts a program with this PC's own graphics driver
broken, only in that program's memory, to see that the launcher opens all the same (`crates/testkit/src/broken_driver.rs`
says what else it can do).

`vendor/wgpu-hal` is a library with a small change of ours, which `vendor/README.md` explains.

`sh scripts/check-systems.sh` checks the launcher's own code for Linux and macOS. The C parts of the libraries
are left out there.

## A release
`TOOLS=<folder with the tools> sh scripts/package.sh` makes the zip, its signature and the notes for the release page in
`local/release`. It wants the key from `local/keys`, which `launcher-test key` makes, with its public half in
`branding.toml`. The program has Microsoft's C runtime inside, so it starts on a new Windows too. `sh scripts/package.sh
try` builds the same program with the scripted runs in it, for `launcher-test run --release <script> ...`.

`scripts/try-zip.ps1` tries the finished zip the way a player gets it. It unzips it, installs a port from GitHub with
the program inside, plays it and starts the launcher once more. The program of a release has no scripted runs, but it
knows two words for this. `--test <folder>` keeps everything it reads and writes in that folder, and `--behind` keeps its
window and the games' behind all others, silent.
