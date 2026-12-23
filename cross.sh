#!/bin/bash
# Builds the CardputerZero binary on an x86-64 PC. Needs Rust and zig 0.13 (ZIG=/path/to/zig).
cd "$(dirname "$0")" || exit 1
export ZIG="${ZIG:-$(command -v zig)}"
T=aarch64_unknown_linux_musl
export CC_$T="$PWD/tools/zigcc" AR_$T="$PWD/tools/zigar"
# the last setting keeps this PC's folder names out of the program
exec cargo build --release --target aarch64-unknown-linux-musl --target-dir target/a64 \
  --config "target.aarch64-unknown-linux-musl.rustflags=[\"--remap-path-prefix=$HOME=/build\"]" "$@"
