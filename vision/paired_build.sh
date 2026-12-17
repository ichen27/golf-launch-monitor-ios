#!/usr/bin/env bash
# Compile outside the checkout beside the unmodified camera exports.
set -euo pipefail
cd "$(dirname "$0")/.."
out=${1:?Pass an absolute private replay directory}
[[ "$out" == /* && -d "$out/Portrait" && -d "$out/Experimental/Strike" && -d "$out/Fixtures" ]]
for name in StrikeFit Strike/{ball,club,optical,launch,spin,approach}; do
  test -s "$out/Experimental/$name.json"
done
mkdir -p "$out/iOS"
if ! test -e "$out/iOS/Fixtures"; then ln -s ../Fixtures "$out/iOS/Fixtures"; fi
test "$out/iOS/Fixtures" -ef "$out/Fixtures"
bash vision/portrait_native/build.sh "$out/Portrait-run"
bash iOS/Tools/strike-audit.sh "$out/Lead-run"
xcrun swiftc -j 2 -num-threads 2 -O -parse-as-library \
  iOS/Core/{Calibration,Launch,Ball,Spin,HorizontalDelivery,FoamFlight,Placement,Rotation}.swift \
  iOS/App/{Analysis,TrajectoryDetector,ContrastTrack,ContrastCandidates}.swift \
  iOS/App/Experimental/{ClubLab,ClubTrack}.swift iOS/Tools/ImpactViews.swift -o "$out/Trail-run"
