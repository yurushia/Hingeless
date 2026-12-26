#!/usr/bin/env bash
# Ubuntu runners need the same SDL headers as the portable build.
set -euo pipefail
scripts=$(dirname "$(realpath "$0")")
sudo apt-get update -qq
sudo xargs apt-get install -y --no-install-recommends < "$scripts/linux-packages.txt"
export CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_OPT_LEVEL=1
exec "$scripts/test.sh" --release
