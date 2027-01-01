#!/bin/bash
# Build the private field variant with the same Rust tracker on arm64 iPhone
# and Apple Silicon simulator. Forward xcodebuild arguments after the SDK.
set -euo pipefail
case "${1:-}" in
  iphoneos) target=aarch64-apple-ios ;;
  iphonesimulator) target=aarch64-apple-ios-sim ;;
  *) echo "Usage: bash iOS/Tools/build-play.sh iphoneos|iphonesimulator <xcodebuild arguments>" >&2; exit 2 ;;
esac
sdk="$1"; shift
: "${DIMPLE_PLAY_MODELS:?Provide the verified detector and spin directory}"
: "${DIMPLE_PLAY_TRACKER:?Provide the approved Main tracker freeze}"
if [[ -n "${DIMPLE_CI_TOOLS:-}" ]]; then
  echo "error: Unset DIMPLE_CI_TOOLS before building Play." >&2
  exit 1
fi
repo="$(cd "$(dirname "$0")/../.." && pwd -P)"
if [[ -n "${DIMPLE_RUST_HOME:-}" ]]; then
  export CARGO_HOME="$DIMPLE_RUST_HOME/cargo" RUSTUP_HOME="$DIMPLE_RUST_HOME/rustup"
fi
export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
out="${CARGO_TARGET_DIR:-$repo/rust/play-tracker/target}"
mkdir -p "$out"
out="$(cd "$out" && pwd -P)"
cargo build --locked --release --jobs 2 --target "$target" --target-dir "$out" \
  --manifest-path "$repo/rust/play-tracker/Cargo.toml"
lib="$out/$target/release/libdimple_play_tracker.a"
test -s "$lib"
exec xcodebuild "$@" -sdk "$sdk" ARCHS=arm64 SWIFT_OPTIMIZATION_LEVEL=-O \
  "DIMPLE_PLAY_MODELS=$DIMPLE_PLAY_MODELS" "DIMPLE_PLAY_TRACKER=$DIMPLE_PLAY_TRACKER" \
  'OTHER_SWIFT_FLAGS=$(inherited) -DDIMPLE_PLAY_RUST' \
  "OTHER_LDFLAGS=\$(inherited) \"$lib\""
