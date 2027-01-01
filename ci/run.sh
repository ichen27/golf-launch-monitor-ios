#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/rust/lead/target}"
cargo fmt --manifest-path rust/course/Cargo.toml -- --check
cargo test --manifest-path rust/course/Cargo.toml --locked -j 2
cargo fmt --manifest-path ci/camera/Cargo.toml -- --check
cargo test --manifest-path ci/camera/Cargo.toml --locked -j 2
cargo fmt --manifest-path rust/lead/Cargo.toml -- --check
cargo test --manifest-path rust/lead/Cargo.toml --locked -j 2
cargo fmt --manifest-path rust/play-tracker/Cargo.toml -- --check
cargo test --manifest-path rust/play-tracker/Cargo.toml --locked -j 2 -- --test-threads=1
cargo fmt --manifest-path rust/ios-tools/Cargo.toml -- --check
cargo test --locked --all-features -j 2 --manifest-path rust/ios-tools/Cargo.toml
cargo fmt --manifest-path rust/vision/Cargo.toml -- --check
if [[ -z "${LIBTORCH:-}" && -d /opt/homebrew/opt/pytorch/lib ]]; then
  export LIBTORCH=/opt/homebrew/opt/pytorch
fi
: "${LIBTORCH:?Set LIBTORCH to a native LibTorch 2.10.0 prefix as described in rust/vision/README.md}"
case "$(uname -s)" in
  Linux) export LD_LIBRARY_PATH="$LIBTORCH/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" ;;
  Darwin) export DYLD_LIBRARY_PATH="$LIBTORCH/lib${DYLD_LIBRARY_PATH:+:$DYLD_LIBRARY_PATH}" ;;
esac
cargo test --locked -j 2 --manifest-path rust/vision/Cargo.toml -- --test-threads=1

# Native physics, archived study and browser replay parity.
node --test course/range/range.test.js tests/arc_trajectory.test.mjs tests/material_replay.test.mjs tests/compliant_strike.test.mjs tests/spin_study.test.mjs tests/iron_replay.test.mjs

# Browser flight and course checks use only built-in Node modules.
node --test course/physics.test.js course/session.test.js course/unity.test.js
