#!/bin/bash
set -euo pipefail
if [[ $# != 1 || -e "$1" || -L "$1" ]]; then
  echo "Provide a new path for the native observation tool." >&2
  exit 2
fi
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d "$(dirname "$1")/.detector.XXXXXX")
trap 'rm -rf "$work"' EXIT
sed '/^\/\/\/ Regulation experiments/,$d' "$here/../Core/Calibration.swift" > "$work/Pixel.swift"
sed '/^  \/\/\/ Reject stale/,$d' "$here/../Core/SwingSpace.swift" > "$work/Space.swift"
echo '}' >> "$work/Space.swift"
cp "$here/LeadTemporalBridge.swift" "$work/main.swift"
xcrun swiftc -O -whole-module-optimization -j 2 -num-threads 2 \
  "$here/../Core/FlightDetector.swift" "$here/../Core/LeadTemporal.swift" "$work"/{Pixel,Space,main}.swift -o "$1"
