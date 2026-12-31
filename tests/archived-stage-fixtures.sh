#!/bin/bash
# Historical parser tests only. Xcode builds cannot opt into this path.
set -euo pipefail
: "${TARGET_BUILD_DIR:?}" "${UNLOCALIZED_RESOURCES_FOLDER_PATH:?}" "${SRCROOT:?}"
if [[ -n "${PLATFORM_NAME:-}" || -n "${XCODE_PRODUCT_BUILD_VERSION:-}" || -d "$SRCROOT/SwingScope.xcodeproj" ]]; then
  echo "Deprecated model fixtures cannot be used for an app build." >&2
  exit 1
fi
export DIMPLE_PARSER_FIXTURE_ROOT="$SRCROOT"
root=$(cd "$(dirname "$0")/.." && pwd)
# Minimal fixture environments may preserve only PATH from the Rust toolchain.
if [[ -z "${CARGO_HOME:-}" && -z "${RUSTUP_HOME:-}" ]]; then
  launcher=$(command -v cargo || true)
  if [[ "$launcher" == */rust/cargo/bin/cargo && -d "${launcher%/cargo/bin/cargo}/rustup" ]]; then
    export CARGO_HOME="${launcher%/bin/cargo}" RUSTUP_HOME="${launcher%/cargo/bin/cargo}/rustup"
  fi
fi
exec cargo run -q --locked --jobs 2 --features archived-fixtures \
  --manifest-path "$root/rust/ios-tools/Cargo.toml" -- archived-fixtures
