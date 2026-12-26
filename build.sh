#!/bin/sh
# Builds the PC app into bin/. Needs Rust, a C compiler and the ALSA and udev headers.
set -e
cd "$(dirname "$(readlink -f "$0")")"
cargo build --release -p hingeless
mkdir -p bin
strip -o bin/hingeless.new "${CARGO_TARGET_DIR:-target}/release/hingeless"
mv bin/hingeless.new bin/hingeless
