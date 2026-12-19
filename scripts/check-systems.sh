#!/bin/sh
# Compiles the launcher for Linux and for macOS on Apple's processors without building programs, so a
# change that would break those systems shows at once. Needs the two Rust targets (rustup) and Zig as
# the C compiler for them (docs/building.md). ZIG names its program.
set -u
root=$(cd "$(dirname "$0")/.." && pwd)
: "${ZIG:=zig}"
export CARGO_HOME="${CARGO_HOME:-$root/local/cargo-home}" CARGO_TARGET_DIR="$root/local/target-check"
export ZIG_GLOBAL_CACHE_DIR="$root/local/zig-cache" ZIG_LOCAL_CACHE_DIR="$root/local/zig-cache"
bad=0
for pair in x86_64-unknown-linux-gnu=x86_64-linux-gnu aarch64-apple-darwin=aarch64-macos; do
    target=${pair%%=*} zig=${pair#*=} name=$(echo "${pair%%=*}" | tr - _)
    export "CC_$name=$ZIG cc -target $zig" "AR_$name=$ZIG ar" "CRATE_CC_NO_DEFAULTS_$name=1"
    if cargo check --manifest-path "$root/Cargo.toml" -p launcher --target "$target" "$@"; then echo "ok      $target"; else echo "FAILED  $target"; bad=1; fi
done
exit $bad
