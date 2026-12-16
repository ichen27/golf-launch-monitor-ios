#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/../.."
out="${1:-private/study-replay}"
mkdir -p "$out/Fixtures"
cp iOS/Fixtures/NativePhysics.js "$out/Fixtures/"
xcrun swiftc -O -parse-as-library iOS/Core/*.swift \
  iOS/App/{Analysis,TrajectoryDetector,ContrastTrack,ContrastCandidates,StudyDetector,StudyPipeline,StudyStrike}.swift \
  iOS/App/Experimental/{ClubLab,ClubTrack}.swift iOS/Tools/StudyReplay.swift -o "$out/replay"
