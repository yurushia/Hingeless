#!/bin/bash
# Builds libsmt4.so and libSDL3.so for Android into the folder given. android/build.py calls it.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"; T="$HERE/../../android-tools"; OUT="${1:?the folder to put the libraries in}"
WORK="$HERE/../target/smt4"; API=30; mkdir -p "$WORK" "$OUT"
. "$T/env.sh"
CM="$T/sdk/cmake/3.31.6/bin"
[ -f "$WORK/sdl/build.ninja" ] || "$CM/cmake" -S "$T/src/SDL3-3.4.22" -B "$WORK/sdl" -G Ninja -DCMAKE_MAKE_PROGRAM="$CM/ninja" \
    -DCMAKE_TOOLCHAIN_FILE="$ANDROID_NDK_HOME/build/cmake/android.toolchain.cmake" -DANDROID_ABI=arm64-v8a -DANDROID_PLATFORM=android-$API \
    -DANDROID_STL=c++_static -DCMAKE_BUILD_TYPE=Release -DSDL_SHARED=ON -DSDL_STATIC=OFF -DSDL_TESTS=OFF \
    -DCMAKE_PROJECT_SDL3_INCLUDE="$HERE/sdl/sdl.cmake" > "$WORK/cmake.log"
"$CM/ninja" -C "$WORK/sdl" > "$WORK/ninja.log"
# Cargo takes a path with spaces only from a list split by 0x1f.
unset CARGO_TARGET_AARCH64_LINUX_ANDROID_RUSTFLAGS CARGO_TARGET_DIR
export CARGO_HOME="$T/cargo" CARGO_ENCODED_RUSTFLAGS="$(printf '%s\x1f%s\x1f%s' "-Lnative=$WORK/sdl" "--remap-path-prefix=$HOME=/build" "-Clink-arg=-Wl,-z,max-page-size=16384")"
cd "$HERE"
export CARGO_NET_OFFLINE=true
"$CARGO" build --locked --release --target aarch64-linux-android --target-dir "$WORK/cargo" --example masakado_android --features android
STRIP="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-strip"
"$STRIP" --strip-unneeded "$WORK/sdl/libSDL3.so" -o "$OUT/libSDL3.so"
"$STRIP" --strip-unneeded "$WORK/cargo/aarch64-linux-android/release/examples/libmasakado_android.so" -o "$OUT/libsmt4.so"
