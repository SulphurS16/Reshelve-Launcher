#!/bin/sh
# Checks the launcher's own code for Linux and for macOS on Apple's processors without building
# programs, so a change that would break those systems shows at once. Needs only the two Rust targets
# (rustup). The C parts of the libraries are left out: they are built when those systems' builds start.
set -u
root=$(cd "$(dirname "$0")/.." && pwd)
export CARGO_HOME="${CARGO_HOME:-$root/local/cargo-home}"
cargo build --manifest-path "$root/Cargo.toml" -p launcher-testkit --bin no-cc || exit 2
stub=$root/target/debug/no-cc
[ -f "$stub.exe" ] && stub=$(cygpath -m "$stub.exe")
export CARGO_TARGET_DIR="$root/local/target-check"
bad=0
for target in x86_64-unknown-linux-gnu aarch64-apple-darwin; do
    name=$(echo "$target" | tr - _)
    export "CC_$name=$stub" "CXX_$name=$stub" "AR_$name=$stub"
    if cargo check --manifest-path "$root/Cargo.toml" -p launcher --no-default-features --features driver --target "$target" "$@"; then echo "ok      $target"; else echo "FAILED  $target"; bad=1; fi
done
exit $bad
