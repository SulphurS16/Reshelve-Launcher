#!/bin/sh
# Makes a release as a player gets it, in local/release: the zip, its signature and the text for its page
# (docs/building.md). Uploads nothing. TOOLS is the folder with the tools named there, each in a folder of its own.
set -e
cd "$(dirname "$0")/.."
here=$(cygpath -m "$PWD")
tools=${TOOLS:?names the folder with the tools}
export CARGO_HOME="$here/local/cargo-home" CMAKE="${CMAKE:-$tools/cmake-4.4.3-windows-x86_64/bin/cmake.exe}"
mkdir -p local/release
"$tools/cargo-about-0.9.3-x86_64-pc-windows-msvc/cargo-about.exe" generate --offline --no-default-features --features build-sdl \
    -m crates/app/Cargo.toml -c about.toml docs/release/libraries.hbs -o local/release/libraries.txt
# Without the driver of the scripted runs, and without the folders of this PC in the program's messages.
index=$(ls -d "$here"/local/cargo-home/registry/src/*/ | head -1)
CFLAGS="/d1trimfile:$(cygpath -w "$here")\\" CXXFLAGS="/d1trimfile:$(cygpath -w "$here")\\" \
RUSTFLAGS="--remap-path-prefix=${index%/}=libraries --remap-path-prefix=$here/local/cargo-home=libraries --remap-path-prefix=$here=reshelve" \
    cargo build --release --no-default-features --features build-sdl -p launcher
cargo run -q -p launcher-testkit --bin launcher-test -- pack local/release
