#!/bin/bash
set -eu
cd "$(dirname "$0")/../.."
swiftc -O iOS/Core/{Ball,Calibration,Launch,Spin,FoamFlight}.swift \
  iOS/App/Strike{Capture,Tracker,Launch,Club,Rotation,Analysis}.swift \
  iOS/Tools/StrikeAudit.swift -o "${1:?Supply an output path for the audit executable}"
