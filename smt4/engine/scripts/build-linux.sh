#!/usr/bin/env bash
# Called from a game root. Only mount the inputs used by the portable build.
set -euo pipefail
toolchain=$(rustc +stable --print sysroot)
cache=${CARGO_HOME:-"$HOME/.cargo"}
out="$PWD/target/linux"
mkdir -p "$out"
cargo +stable fetch --locked --target x86_64-unknown-linux-gnu
image=localhost/mido-build:22.04
podman build -t "$image" -f engine/scripts/Containerfile engine/scripts
mounts=()
for src in Cargo.lock Cargo.toml src scripts profiles build.rs assets examples vendor engine/Cargo.toml engine/{src,adapters,examples,scripts,vendor}; do
    if [[ -e $src ]]; then mounts+=(-v "$PWD/$src:/src/$src:ro"); fi
done
podman run --rm --network=none "${mounts[@]}" -v "$out:/out:rw" -v "$toolchain:/toolchain:ro" \
    -v "$cache/registry:/root/.cargo/registry:ro" -e CARGO_TARGET_DIR=/out \
    -e CARGO_BUILD_JOBS -e RAYON_NUM_THREADS "$image" "$@"
