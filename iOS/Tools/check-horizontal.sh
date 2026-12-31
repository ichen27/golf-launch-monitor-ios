#!/bin/bash
# A synthetic check of the app calculation paths. No private fits, phone,
# UI or camera frameworks. Requires Swift 5.9+, Python 3 and Node on Linux.
set -euo pipefail
cd "$(dirname "$0")/../.."
source iOS/Tools/portable/strike-sources.sh
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work/Sources/SwingScope" "$work/Tests/HorizontalTests"
cp iOS/Tools/portable/HorizontalPackage.swift "$work/Package.swift"
cp "${strike_sources[@]}" "$work/Sources/SwingScope/"
cp iOS/Tools/portable/HorizontalIntegrationTests.swift "$work/Tests/HorizontalTests/"
cp iOS/Tests/{HorizontalDelivery,SharedImpact,IronCalibration,StrikeBallML,StrikeLaunch,StrikeNetwork,StrikeRotation}Tests.swift \
  "$work/Tests/HorizontalTests/"
if [[ $(uname -s) == Linux ]]; then
  command -v node >/dev/null || { echo 'Node is required for the Linux flight check.' >&2; exit 1; }
  for module in simd Accelerate JavaScriptCore; do
    mkdir -p "$work/Sources/$module"
    cp "iOS/Tools/portable/$module.swift" "$work/Sources/$module/"
  done
fi
# Keep private models and flight profiles outside the staged fixtures.
mkdir -p "$work/iOS/Fixtures"
cp iOS/Fixtures/NativePhysics.js "$work/iOS/Fixtures/"
unset STRIKE_NETWORK_DIR TRAIL_FIT STRIKE_FIT
smoke=$PWD/iOS/Tools/check-horizontal.py
(
  cd "$work"
  swift test -c release --jobs 2
  bin=$(swift build -c release --show-bin-path)
  python3 -E "$smoke" "$bin/SwingScope"
)
