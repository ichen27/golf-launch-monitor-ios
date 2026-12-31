#!/bin/bash
# Stage current models and offline prompts only after checking the full set.
set -euo pipefail
if [[ "${PLATFORM_NAME:-}" == iphoneos && "${SWIFT_OPTIMIZATION_LEVEL:-}" == -Onone ]]; then
  echo "warning: Live camera scans can expire before Dimple arms. Use the project default -O for phone testing."
fi
: "${TARGET_BUILD_DIR:?}" "${UNLOCALIZED_RESOURCES_FOLDER_PATH:?}" "${SRCROOT:?}"
resources="$TARGET_BUILD_DIR/$UNLOCALIZED_RESOURCES_FOLDER_PATH"
if [[ -n "${DIMPLE_CI_TOOLS:-}" ]]; then
  # The isolated camera host supplies a reviewed executable and needs no Rust
  # cache, online dependency resolution, shell profile or training checkout.
  [[ "$DIMPLE_CI_TOOLS" == /* && -x "$DIMPLE_CI_TOOLS" ]] || { echo "error: Invalid DIMPLE_CI_TOOLS." >&2; exit 1; }
  "$DIMPLE_CI_TOOLS" stage "$SRCROOT" "$resources"
else
  # Xcode's PATH is different from the shell's. Try rustup and Homebrew and
  # support a toolchain installed next to code/ on a shared development volume.
  repo="$(cd "$(dirname "$0")/../.." && pwd -P)"
  manifest="$repo/ci/camera/Cargo.toml"
  if [[ -n "${DIMPLE_RUST_HOME:-}" ]]; then
    export CARGO_HOME="$DIMPLE_RUST_HOME/cargo" RUSTUP_HOME="$DIMPLE_RUST_HOME/rustup"
  elif [[ -z "${CARGO_HOME:-}" && "$repo" == /Volumes/*/code/* ]]; then
    rust="${repo%%/code/*}/tools/rust"
    if [[ -x "$rust/cargo/bin/cargo" && -d "$rust/rustup" ]]; then
      export CARGO_HOME="$rust/cargo" RUSTUP_HOME="$rust/rustup"
    fi
  fi
  export PATH="${CARGO_HOME:-$HOME/.cargo}/bin:/opt/homebrew/bin:/usr/local/bin:$PATH"
  command -v cargo >/dev/null || { echo "error: Install Rust or set DIMPLE_CI_TOOLS to the reviewed dimple-camera-tools executable." >&2; exit 1; }
  # Host staging uses the macOS toolchain, even during a device build.
  unset SDKROOT IPHONEOS_DEPLOYMENT_TARGET CARGO_BUILD_TARGET
  cargo run --quiet --locked --jobs 2 --manifest-path "$manifest" \
    --bin dimple-camera-tools -- stage "$SRCROOT" "$resources"
fi
if [[ -z "${DIMPLE_FLIGHT_DETECTOR:-}" && "${PLATFORM_NAME:-}" == "iphoneos" ]]; then
  echo "warning: Missing DIMPLE_FLIGHT_DETECTOR. Live regulation shots will have no 3D reading."
fi
