#!/usr/bin/env bash
# These UI tests end before gameplay. Never sign or distribute this test host.
set -euo pipefail
cd "$(dirname "$0")/.."

# These checks use synthetic inputs only. Camera weights and player videos
# stay outside the hosted test bundle.
camera_tests=(
  -only-testing:SwingScopeTests/FlightTests/testRealOnlySpinPriorRejectsDeprecatedModels
  -only-testing:SwingScopeTests/FlightTests/testSpinRouting
  -only-testing:SwingScopeTests/LeadTemporalTests
  -only-testing:SwingScopeTests/LeadUltraWideTests
  -only-testing:SwingScopeTests/StrikeTrackerTests/testLeadAutomaticSetupNeedsOneBallInsideTheSearchArea
  -only-testing:SwingScopeTests/LeadMountTests
  -only-testing:SwingScopeTests/StrikeCaptureTests/testLeadScoringIssueSeparatesShotLabFromScoredGames
  -only-testing:SwingScopeTests/LiveBall3DTests/testNativeLeadPreRollReusesStorageWithoutOverwritingEarlierFrames
  -only-testing:SwingScopeTests/LiveBall3DTests/testMainMeasurementNeverScoresAnIncompleteSensorWindow
  -only-testing:SwingScopeTests/LiveBall3DTests/testMainNativeBallUsesOriginalPixelsAndCorrectsRowTimeOnlyOnce
  -only-testing:SwingScopeTests/LiveBall3DTests/testLeadMainSensorPitchAndArchive
  -only-testing:SwingScopeTests/LiveBall3DTests/testStationaryBallScaleReconstructsTeeAndBindsEnteredHeight
  -only-testing:SwingScopeTests/LiveBall3DTests/testStationaryScaleNeverUsesDepartureOrFlightPixels
  -only-testing:SwingScopeTests/StrikeClubTests/testLeadMainClubApproachIsMeasuredOnSensorPlane
  -only-testing:SwingScopeTests/StrikeClubTests/testNativeLeadReplayPreservesTimesAndFittedGaps
  -only-testing:SwingScopeTests/StrikeClubTests/testNativeReplayReadoutKeepsEventValuesSeparateFromLiveSamples
  -only-testing:SwingScopeTests/StrikeClubTests/testLeadShaftCannotUnlockBallOrFlight
  -only-testing:SwingScopeTests/StrikeClubTests/testLeadRecoveryRequiresAVisibleMovingHead
  -only-testing:SwingScopeTests/StrikeClubTests/testMatProjectionAndWideFaceOffsets
  -only-testing:SwingScopeTests/PlayAndHistoryTests/testPlayAllowsOnlyLeadAndSkipsOlderMountsWithoutChangingTheirSavedIdentity
  -only-testing:SwingScopeUITests/RecorderTests/testLeadOnlyPlayIgnoresSavedMounts
  -only-testing:SwingScopeTests/CameraLabTests
  -only-testing:SwingScopeTests/CameraLabCaptureTests
  -only-testing:SwingScopeTests/CameraLabWriterTests
  -only-testing:SwingScopeTests/CameraLabReadsTests
  -only-testing:SwingScopeUITests/CameraLabUITests
  -only-testing:SwingScopeTests/MatScanTests
  -only-testing:SwingScopeTests/StereoFloorTests
  -only-testing:SwingScopeTests/StereoHandoffTests
  -only-testing:SwingScopeTests/StereoTrialTests
  -only-testing:SwingScopeTests/StrikeCaptureTests/testARProbeKeepsFiveSpacedFramesAndRestartsAfterFocusOrTimingLoss
  -only-testing:SwingScopeTests/StrikeCaptureTests/testARProbeRejectsChangingCalibrationSourceAndResolution
  -only-testing:SwingScopeTests/SwingReconstructionTests
  -only-testing:SwingScopeTests/ClubTrack3DTests
  -only-testing:SwingScopeTests/GolferTrackTests
  -only-testing:SwingScopeTests/BallContinuationTests
  -only-testing:SwingScopeTests/AirborneTrackTests/testFitsTimeAndReprojectsAfterGapsWithoutAimOrDiameter
  -only-testing:SwingScopeTests/AirborneTrackTests/testLeftAndRightSideViewsKeepVelocitySign
  -only-testing:SwingScopeTests/AirborneTrackTests/testUprightBehindUsesCameraGravityAndCanFitAfterTimeZero
  -only-testing:SwingScopeTests/AirborneTrackTests/testToleratesBlurAndDropsAnIsolatedBadCenter
  -only-testing:SwingScopeTests/AirborneTrackTests/testRejectsAmbiguousDepthEvenWithNearPerfectCenters
  -only-testing:SwingScopeTests/AirborneTrackTests/testLowConfidenceReflectsDepthSensitivityEvenWhenTheFitIsExact
  -only-testing:SwingScopeTests/AirborneTrackTests/testRejectsStaticMalformedAndInsufficientMotion
  -only-testing:SwingScopeTests/GameTests/testTrailStereoAppliesScaleWithoutSettingAimAndFreezesBeforeAnalysis
  -only-testing:SwingScopeTests/GameTests/testTrailStereoFailureManualOverrideRestartAndScanIsolation
  -only-testing:SwingScopeTests/ImpactSessionTests/testStereoImpactGeometrySurvivesNoReadArchive
  -only-testing:SwingScopeTests/ImpactSessionTests/testImpactStereoCannotRestoreAfterMovementOrRestart
  -only-testing:SwingScopeTests/ImpactSessionTests/testRejectedStereoRetainsEvidenceWithManualHeight
  -only-testing:SwingScopeTests/FullSwingTests/testNativeBallProbeUsesSensorFocalAndRefinesCenter
  -only-testing:SwingScopeTests/FullSwingTests/testBallGuideRequiresFreshLockAndCarriesHeightIntoRealShotPath
  -only-testing:SwingScopeTests/FullSwingTests/testGroundScanFollowsTheTakeWithoutChangingCalibration
  -only-testing:SwingScopeTests/ImpactSessionTests/testTrailGroundScanExpiresWithCameraAndRound
  -only-testing:SwingScopeTests/ImpactSessionTests/testImpactGroundScanSurvivesArchiveWithoutAffectingShots
  -only-testing:SwingScopeTests/GameTests/testTrailARAppliesOnlyVerifiedGeometryAndArchivesBothSources
  -only-testing:SwingScopeTests/GameTests/testTrailARFailureManualAndStereoRetryKeepSeparateEvidence
  -only-testing:SwingScopeTests/GameTests/testTrailARCannotApplyWithoutMatchingScan
  -only-testing:SwingScopeTests/GameTests/testTrailRescanPreservesRoundAndCancelsStaleCalibration
  -only-testing:SwingScopeTests/ImpactSessionTests/testVerifiedARImpactSavesGroundAndSuppliesReplayForBothMounts
  -only-testing:SwingScopeTests/ImpactSessionTests/testImpactARCannotApplyAfterFailureMovementOrReuse
  -only-testing:SwingScopeTests/FullSwingTests/testVerifiedARCalibratesBehindAndFreezesEachShot
  -only-testing:SwingScopeTests/FullSwingTests/testARRecordOnlyRetainsBothScanAndVerifiedMountAcrossPositions
  -only-testing:SwingScopeTests/FullSwingTests/testRejectedARDoesNotReplaceManualHeightOrReactivateAfterSkip
  -only-testing:SwingScopeUITests/MatScanUITests
  -only-testing:SwingScopeTests/BehindContactTests
  -only-testing:SwingScopeTests/BehindSwingMotionTests
  -only-testing:SwingScopeTests/BehindStrikeTests
  -only-testing:SwingScopeTests/BehindVideoModelTests
  -only-testing:SwingScopeTests/PortraitAnalysisTests/testBehindPredictionDoesNotOverrideLaunchChecks
)

# The installed controller supplies a pinned, credential-free binary. A hosted
# build compiles the same helper for the exact proposed checkout.
if [[ -z "${DIMPLE_CI_TOOLS:-}" ]]; then
  tools_dir="${CARGO_TARGET_DIR:-$PWD/ci/camera/target}"
  cargo build --locked -j2 --manifest-path ci/camera/Cargo.toml \
    --bin dimple-camera-tools --target-dir "$tools_dir"
  # Xcode stages resources in a separate test host. A relative Cargo target
  # works here but will resolve against a different directory in its build phase.
  DIMPLE_CI_TOOLS="$(cd "$tools_dir" && pwd -P)/debug/dimple-camera-tools"
fi
[[ "$DIMPLE_CI_TOOLS" == /* && -f "$DIMPLE_CI_TOOLS" && -x "$DIMPLE_CI_TOOLS" ]] || {
  echo "Expected an absolute path to an executable camera test helper." >&2
  exit 1
}

run_tests() {
  local results="$SCAN_HOST/Camera.xcresult"
  xcodebuild test-without-building -xctestrun "$SCAN_HOST"/DerivedData/Build/Products/*.xctestrun \
    -destination "platform=iOS Simulator,id=$SCAN_PHONE" -parallel-testing-enabled NO -jobs 2 \
    -resultBundlePath "$results" "${camera_tests[@]}"
  # Xcode can exit successfully if a test selector no longer matches.
  xcrun xcresulttool get test-results summary --path "$results" | "$DIMPLE_CI_TOOLS" summary
}

if [[ "${1:-all}" == test ]]; then
  run_tests
  exit
fi

# The simulator uses a fallback. Check the actual ARKit branch against the device SDK.
xcrun swiftc -typecheck -swift-version 5 -target arm64-apple-ios17.0 \
  -sdk "$(xcrun --sdk iphoneos --show-sdk-path)" \
  iOS/Core/{Ball,Calibration,MatScan}.swift iOS/App/{Theme,MatScanView}.swift

# Keep the app's mandatory Unity packaging step intact. Only the temporary
# simulator test host omits the private course player. It cannot run a game.
host="$(mktemp -d "${TMPDIR:-/tmp}/camera.XXXXXXXX")"
owned_device=""
cleanup() {
  if [[ -n "$owned_device" ]]; then
    xcrun simctl shutdown "$owned_device" >/dev/null 2>&1 || true
    xcrun simctl delete "$owned_device" || echo "Could not delete $owned_device" >&2
  fi
  rm -rf "$host"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
trap 'exit 129' HUP
# Check the native landscape extractor separately from the iPhone app.
# A missing movie must retain its ID and position without inventing features.
bash iOS/Tools/behind-video-features.sh "$host/features"
id=10000000-0000-4000-8000-000000000001
printf '[{"id":"%s","movie":"%s/%s/swing.mov","anchor":{"x":480,"y":270},"marker":1}]' \
  "$id" "$host" "$id" > "$host/missing.json"
for view in lead trail close; do
  "$host/features" --side "$view" "$host/missing.json" | \
    "$DIMPLE_CI_TOOLS" check-extractor "$id" "$view"
done
mkdir "$host/iOS"
ln -s "$PWD/course" "$PWD/examples" "$host/"
ln -s "$PWD"/iOS/{App,Core,Fixtures,Tests,UITests,Tools} "$host/iOS/"
project="$host/iOS/SwingScope.xcodeproj"
cp -R iOS/SwingScope.xcodeproj "$project"
sed -i '' '/\/\* Embed golf player on iPhone \*\/,$/d' "$project/project.pbxproj"
plutil -lint "$project/project.pbxproj"

if [[ "${1:-all}" == build ]]; then
  device=$(xcrun simctl list devices available -j | "$DIMPLE_CI_TOOLS" device)
else
  # simctl chooses the newest installed runtime compatible with this model.
  owned_device=$(xcrun simctl create "${DIMPLE_CI_DEVICE_NAME:-Camera-$(uuidgen)}" \
    com.apple.CoreSimulator.SimDeviceType.iPhone-17)
  device="$owned_device"
fi
# GolfRuntime references the executable header. Link the app directly, as in a device build.
xcodebuild build-for-testing -project "$project" -scheme SwingScope -configuration Debug \
  -destination "platform=iOS Simulator,id=$device" -derivedDataPath "$host/DerivedData" \
  -parallel-testing-enabled NO -jobs 2 SWIFT_OPTIMIZATION_LEVEL=-Onone ENABLE_DEBUG_DYLIB=NO \
  "DIMPLE_CI_TOOLS=$DIMPLE_CI_TOOLS" \
  "${camera_tests[@]}"

if [[ "${1:-all}" == build ]]; then
  printf 'DIMPLE_CI_TOOLS=%s\n' "$DIMPLE_CI_TOOLS" >> "$GITHUB_ENV"
  printf 'SCAN_HOST=%s\nSCAN_PHONE=%s\n' "$host" "$device" >> "$GITHUB_ENV"
  trap - EXIT
else
  xcrun simctl bootstatus "$device" -b
  SCAN_HOST="$host"
  SCAN_PHONE="$device"
  run_tests
fi
