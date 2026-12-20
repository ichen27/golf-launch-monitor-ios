#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
binary="${1:-private/native/portrait-burst}"
mkdir -p "$(dirname "$binary")"
xcrun swiftc -O iOS/Core/{Calibration,Launch,Ball,Spin,HorizontalDelivery,FoamFlight,Placement,Rotation}.swift \
  iOS/App/{Analysis,TrajectoryDetector,ContrastTrack,ContrastCandidates}.swift \
  iOS/App/Experimental/{ClubLab,ClubTrack}.swift \
  iOS/App/{PortraitDetector,PortraitSolver}.swift \
  vision/portrait_native/main.swift -o "$binary"
