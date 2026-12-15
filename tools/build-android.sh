#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
case "${1:-}" in
    "") release=() ;;
    --release|-r) release=(--release) ;;
    *) echo "usage: $0 [--release]" >&2; exit 2 ;;
esac
cargo ndk -t arm64-v8a -t x86_64 --platform 30 --link-libcxx-shared -o android/app/src/main/jniLibs \
    build -p majiro-android --lib --locked -j 2 "${release[@]}"
./gradlew -p android assembleDebug assembleRelease --no-daemon --max-workers=2
