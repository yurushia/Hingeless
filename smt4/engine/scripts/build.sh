#!/usr/bin/env bash
set -euo pipefail
if [[ $(uname -s) == Linux ]] && command -v cmake >/dev/null; then
    export CMAKE="$(realpath "$(dirname "$0")/cmake-sdl")"
    set -- --features bundled-sdl "$@"
fi
exec cargo build --locked --release "$@"
