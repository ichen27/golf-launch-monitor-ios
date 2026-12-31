#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo fmt --manifest-path rust/lead/Cargo.toml -- --check
cargo test --manifest-path rust/lead/Cargo.toml --locked -j 2
python -m pip install -r requirements-dev.txt
python -m ruff check .
node --test course/range/range.test.js tests/arc_trajectory.test.mjs tests/material_replay.test.mjs tests/compliant_strike.test.mjs tests/spin_study.test.mjs tests/iron_replay.test.mjs
python -m ruff format --check .
python -m unittest discover -s tests -v

# Browser flight and course checks use only built-in Node modules.
node --test course/physics.test.js course/session.test.js course/unity.test.js
