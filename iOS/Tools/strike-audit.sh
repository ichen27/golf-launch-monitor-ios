#!/bin/bash
set -eu
cd "$(dirname "$0")/../.."
flags=(-O)
if [[ "${STRIKE_TRAINING:-0}" == 1 ]]; then flags+=(-DSTRIKE_TRAINING); fi
swiftc "${flags[@]}" iOS/Core/{Ball,Calibration,Launch,Spin,FoamFlight}.swift \
  iOS/App/Strike{Capture,Tracker,Launch,Club,Rotation,Analysis,Network,ClubML,BallML,DeliveryML,Approach}.swift \
  iOS/App/TrailImpact.swift iOS/Tools/StrikeAudit.swift -o "${1:?Supply an output path for the audit executable}"
