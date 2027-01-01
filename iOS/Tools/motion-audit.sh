#!/bin/bash
# Build the macOS replay reader against the exact Swift predictor used on iOS.
set -euo pipefail
cd "$(dirname "$0")/../.."
output="${1:?Pass the output executable path, next to the private Portrait directory}"
scratch="$(mktemp -d)"
trap 'rm -f "$scratch/CaptureInfo.swift"; rmdir "$scratch"' EXIT
# Import only capture metadata and the club labels used to validate geometry. The rest of Records owns the app UI and game state.
{
  echo 'import Foundation'
  sed -n '/^enum ExposureLimit:/,/^}/p; /^struct CaptureInfo:/,/^}/p; /^enum ClubBag {$/,/^}/p' iOS/App/Records.swift
  # The continuous clip also resolves its owner directory and position label.
  echo 'enum Store {'
  sed -n '/^  static func library(for golferID:/,/^  }$/p' iOS/App/Records.swift
  echo '}'
  sed -n '/^enum PhonePosition: String {$/,/^  case behind, trail, lead$/p; /^  var label: String {$/,/^  }$/p' iOS/App/PositionPicker.swift
  echo '}'
  echo 'extension FullSwingViewpoint {'
  sed -n '/^  var position: PhonePosition {$/,/^  }$/p' iOS/App/FullSwingView.swift
  echo '}'
} > "$scratch/CaptureInfo.swift"
xcrun swiftc -whole-module-optimization \
  iOS/Core/{StereoFrame,StereoFloor,StereoHandoff,StereoTrial,LeadOptics,LeadMount}.swift \
  iOS/Core/{Calibration,Launch,Ball,Spin,HorizontalDelivery,FoamFlight,Placement,Rotation}.swift \
  iOS/App/{Analysis,TrajectoryDetector,ContrastTrack,ContrastCandidates}.swift \
  iOS/App/Experimental/{ClubLab,ClubTrack}.swift \
  iOS/App/{FullSwingClip,PortraitDetector,PortraitSolver,PortraitMovie,PortraitGeometry}.swift \
  iOS/App/{PortraitAnalysis,PortraitContact,PortraitOptical,PortraitClubHead,PortraitClubTrace}.swift \
  iOS/App/{SwingBody,SwingShaft,SwingImpact,SwingMotion,SwingDelivery,SwingPrediction}.swift \
  "$scratch/CaptureInfo.swift" iOS/Tools/MotionAudit.swift -o "$output"
