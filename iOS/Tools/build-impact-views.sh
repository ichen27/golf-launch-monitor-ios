#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
mkdir -p private/native
xcrun swiftc -O -parse-as-library iOS/Core/{Calibration,Launch,Ball,Spin,HorizontalDelivery,FoamFlight,Placement,Rotation}.swift \
  iOS/App/{Analysis,TrajectoryDetector,ContrastTrack,ContrastCandidates}.swift \
  iOS/App/Experimental/{ClubLab,ClubTrack}.swift iOS/Tools/ImpactViews.swift -o private/native/replay
