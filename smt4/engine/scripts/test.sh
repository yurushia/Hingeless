#!/usr/bin/env bash
# Run from the engine root or either game root.
set -euo pipefail
export CMAKE="$(realpath "$(dirname "$0")/cmake-sdl")"
if [[ -d vendor/zakuro-core ]]; then
  # A plain run covers Mido alone. The games leave these packages to Mido.
  # zakuro-gpu needs a real GPU, and an outdated audit in zakuro-aot needs a ROM.
  cargo test --locked --workspace --exclude mido --exclude zakuro-gpu --exclude zakuro-aot "$@"
  cargo test --locked -p zakuro-aot --lib "$@"
fi
exec cargo test --locked --features bundled-sdl "$@"
