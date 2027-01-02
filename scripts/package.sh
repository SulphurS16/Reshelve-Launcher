#!/bin/sh
# Makes a release as a player gets it, in local/release: the zip, its signature and the notes for its page
# (docs/building.md). Uploads nothing. TOOLS is the folder with the tools named there, each in a folder of its own.
#   sh scripts/package.sh        the release
#   sh scripts/package.sh try    the same program with the driver of the scripted runs in it, to try it with
#                                launcher-test run --release scripts/runs/*.run
set -e
cd "$(dirname "$0")/.."
here=$(cygpath -m "$PWD")
tools=${TOOLS:?names the folder with the tools}
export CARGO_HOME="$here/local/cargo-home" CMAKE="${CMAKE:-$tools/cmake-4.4.3-windows-x86_64/bin/cmake.exe}"
# Without the folders of this PC in the program's messages, and with Microsoft's C runtime inside, which a new
# Windows doesn't have.
index=$(ls -d "$here"/local/cargo-home/registry/src/*/ | head -1)
CFLAGS="/d1trimfile:$(cygpath -w "$here")\\"
CXXFLAGS=$CFLAGS
RUSTFLAGS="-C target-feature=+crt-static --remap-path-prefix=${index%/}=libraries --remap-path-prefix=$here/local/cargo-home=libraries --remap-path-prefix=$here=reshelve"
export CFLAGS CXXFLAGS RUSTFLAGS
if [ "${1:-}" = try ]; then
    exec cargo build --release -p launcher
fi
mkdir -p local/release
"$tools/cargo-about-0.9.3-x86_64-pc-windows-msvc/cargo-about.exe" generate --offline --no-default-features --features build-sdl \
    -m crates/app/Cargo.toml -c about.toml docs/release/libraries.hbs -o local/release/libraries.txt
cargo build --release --no-default-features --features build-sdl -p launcher
unset CFLAGS CXXFLAGS RUSTFLAGS
cargo run -q -p launcher-testkit --bin launcher-test -- pack local/release
# Which commit it was made from, for whoever publishes it.
git describe --always --dirty --abbrev=12 --exclude '*' > local/release/commit.txt 2>/dev/null || true
