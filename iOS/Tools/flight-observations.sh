#!/bin/bash
# Compile current native 3D geometry or the pinned 122140 comparison.
# Usage: bash iOS/Tools/flight-observations.sh /path/to/iOS/Core ./airborne
set -euo pipefail
if [[ $# != 2 || -e "$2" || -L "$2" ]]; then
  echo "Provide the Dimple Core directory and a new executable path." >&2
  exit 2
fi
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d "$(dirname "$2")/.flight-build.XXXXXX")
trap 'rm -rf "$work"' EXIT
cp "$1"/{AirborneTrack,Calibration,SwingSpace}.swift "$work/"
cp "$here/FlightObservations.swift" "$work/main.swift"
(
  cd "$work"
  # The current geometry must match this checkout as a unit. A separate
  # pinned snapshot is retained only for reproducing historical results.
  mode=-DCURRENT_3D
  if ! cmp -s AirborneTrack.swift "$here/../Core/AirborneTrack.swift" ||
     ! cmp -s Calibration.swift "$here/../Core/Calibration.swift" ||
     ! cmp -s SwingSpace.swift "$here/../Core/SwingSpace.swift"; then
    mode=-DLEGACY_122140
    shasum -a 256 -c - <<'HASHES'
651887510f4d39c7279c6a213a54684d5bb3eeef5f2ecd22ba29d17e35b90a65  Calibration.swift
d32b005ea764aebd6308cdfb356c961a0ae0e10fc751291705671924c3af57d6  SwingSpace.swift
4afdeb43012df1e74f8b9c721535a320ec80471d1a9f7db6d45114eedb595970  AirborneTrack.swift
HASHES
  fi
  # Supply only the pixel types and geometry. The caller supplies an
  # independently established mount, so no capture or iOS UI is required.
  sed '/^\/\/\/ Regulation experiments/,$d' Calibration.swift > Pixel.swift
  sed '/^  \/\/\/ Reject stale/,$d' SwingSpace.swift > Space.swift
  echo '}' >> Space.swift
  xcrun swiftc "$mode" -O -whole-module-optimization -j 2 -num-threads 2 \
    AirborneTrack.swift Pixel.swift Space.swift main.swift -o airborne
)
mv "$work/airborne" "$2"
