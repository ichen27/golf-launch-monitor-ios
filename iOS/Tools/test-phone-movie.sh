#!/bin/bash
# macOS smoke test. Pass an existing binary to skip compilation.
set -euo pipefail
tools="$(cd "$(dirname "$0")" && pwd)"
if [[ $# -gt 1 ]]; then
    echo "Usage: $0 [PhoneMovie]" >&2
    exit 2
fi
if [[ $# -eq 1 ]]; then
    case "$1" in
        /*) export DIMPLE_PHONE_MOVIE="$1" ;;
        *)  export DIMPLE_PHONE_MOVIE="$PWD/$1" ;;
    esac
fi
exec cargo test --locked -j 2 --manifest-path "$tools/../../rust/lead/Cargo.toml" \
    --test phone_movie -- --ignored --nocapture
