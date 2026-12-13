#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
python -m pip install -r requirements-dev.txt
python -m ruff check .
python -m ruff format --check .
python -m unittest discover -s tests -v

# Browser flight and course checks use only built-in Node modules.
node --test course/physics.test.js course/session.test.js
