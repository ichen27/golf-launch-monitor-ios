#!/bin/bash
# Keep study checkpoints out of normal builds and remove stale optional exports.
set -eu
if [[ "${PLATFORM_NAME:-}" == iphoneos && "${SWIFT_OPTIMIZATION_LEVEL:-}" == -Onone ]]; then
  echo "warning: Live camera scans can expire before Dimple arms. Use the project default -O for phone testing."
fi
: "${TARGET_BUILD_DIR:?}" "${UNLOCALIZED_RESOURCES_FOLDER_PATH:?}" "${SRCROOT:?}"
# Fixtures is an Xcode folder reference. Reject stray model exports before shipping.
while IFS= read -r -d '' path; do
  case "${path#"$SRCROOT/Fixtures/"}" in
    BallNet.bin|DenseBall.bin|PrecisionNet.bin|FoamModel.json|FoamExtended.json|FlightProfile.json|SpinModels.json) ;;
    PhysicsLab.html|NativePhysics.js) ;;
    Replay.json|*/Replay.json|Replay.mov|*/Replay.mov|Preview.jpg|*/Preview.jpg|.DS_Store) ;;
    *) echo "error: Unexpected fixture $path. Keep research weights outside Fixtures."; exit 1 ;;
  esac
done < <(find "$SRCROOT/Fixtures" -type f -print0)
resources="$TARGET_BUILD_DIR/$UNLOCALIZED_RESOURCES_FOLDER_PATH"
voice="$resources/DimpleVoice"
rm -rf "${voice:?}"
if [[ -n "${DIMPLE_VOICE_DIR:-}" ]]; then
  test -s "$DIMPLE_VOICE_DIR/state.ready.mp3" || { echo "error: Missing offline Ready prompt."; exit 1; }
  mkdir -p "$voice"
  # Ship only audio. Keep credentials, generation logs and manifests off the device.
  (
    shopt -s nullglob
    cp "$DIMPLE_VOICE_DIR"/{club,state,carry,left,right}.*.mp3 "$voice/"
  )
fi
fixtures="$resources/Fixtures"
mkdir -p "$fixtures"
# Preserve the installed regulation aerodynamics without shipping any translation weights.
# Older local exports stored the coefficients inside the standard transfer network.
rm -f "$fixtures/FoamModel.json" "$fixtures/FoamExtended.json"
if [[ -s "$SRCROOT/Fixtures/FlightProfile.json" ]]; then
  cp "$SRCROOT/Fixtures/FlightProfile.json" "$fixtures/FlightProfile.json"
elif [[ -s "$SRCROOT/Fixtures/FoamModel.json" ]]; then
  python3 - "$SRCROOT/Fixtures/FoamModel.json" "$fixtures/FlightProfile.json" <<'PROFILE'
import json, sys
from pathlib import Path
values = json.loads(Path(sys.argv[1]).read_text())["coefficients"]
if not isinstance(values, list) or len(values) != 5 or not all(type(x) in (int, float) for x in values):
    raise ValueError("Expected five flight coefficients")
Path(sys.argv[2]).write_text(json.dumps(values, allow_nan=False))
PROFILE
else
  rm -f "$fixtures/FlightProfile.json"
fi
target="$resources/Experimental"
rm -f "$target/TrailFit.json"
if [[ -n "${TRAIL_FIT:-}" ]]; then
  test -s "$TRAIL_FIT" || { echo "error: Missing trail-side calibration."; exit 1; }
  mkdir -p "$target"
  cp "$TRAIL_FIT" "$target/TrailFit.json"
fi
rm -f "$target/StrikeFit.json"
if [[ -n "${STRIKE_FIT:-}" ]]; then
  mkdir -p "$target"
  cp "$STRIKE_FIT" "$target/StrikeFit.json"
fi
if [[ -n "${STRIKE_NETWORK_DIR:-}" ]]; then
  for required in ball club optical; do
    if [[ ! -s "$STRIKE_NETWORK_DIR/$required.json" || ! -s "${STRIKE_FIT:-}" ]]; then
      echo "error: Strike neural builds require StrikeFit and ball, club and optical exports."
      exit 1
    fi
  done
fi
if [[ -n "${STRIKE_NETWORK_DIR:-}" && -s "$STRIKE_NETWORK_DIR/approach.json" ]]; then
  if [[ ! -s "$STRIKE_NETWORK_DIR/launch.json" || ! -s "$STRIKE_NETWORK_DIR/spin.json" ]]; then
    echo "error: Strike approach requires the launch and spin exports."
    exit 1
  fi
fi
for net in ball club optical launch spin approach; do
  rm -f "$target/Strike/$net.json"
  if [[ -n "${STRIKE_NETWORK_DIR:-}" && -s "$STRIKE_NETWORK_DIR/$net.json" ]]; then
    mkdir -p "$target/Strike"
    cp "$STRIKE_NETWORK_DIR/$net.json" "$target/Strike/$net.json"
  fi
done
source_dir="${CLUB_MODEL_DIR:-$SRCROOT/../private/club-lab}"
# Never carry the deprecated fusion network into an incremental build.
rm -f "$target/Fusion.json"
if [[ "${SWINGSCOPE_EXPERIMENTS:-NO}" == YES ]]; then
  if [[ ! -s "$source_dir/Delivery.bin" ]]; then
    echo "error: Missing Delivery.bin. Follow the club study instructions in vision/models/README.md."
    exit 1
  fi
  mkdir -p "$target"
  cp "$source_dir/Delivery.bin" "$target/Delivery.bin"
else
  rm -f "$target/Delivery.bin"
fi

# Keep trail-arm inference separate from landscape fixtures and game scoring.
portrait="$resources/Portrait"
rm -rf "${portrait:?}"
if [[ -n "${PORTRAIT_MODEL_DIR:-}" ]]; then
  mkdir -p "$portrait"
  for asset in PortraitSetup.bin PortraitDense.bin PortraitPrecision.bin PortraitSolver.bin Optical.json Flight.json; do
    if [[ ! -s "$PORTRAIT_MODEL_DIR/$asset" ]]; then
      echo "error: Missing portrait asset $asset."
      exit 1
    fi
    cp "$PORTRAIT_MODEL_DIR/$asset" "$portrait/$asset"
  done
  # Older six-file bundles still use the original station model.
  if [[ -f "$PORTRAIT_MODEL_DIR/PortraitZone.bin" ]]; then
    cp "$PORTRAIT_MODEL_DIR/PortraitZone.bin" "$portrait/"
  fi
  # The pre-impact detector is independent of flight and optional on older bundles.
  if [[ -s "$PORTRAIT_MODEL_DIR/PortraitClub.bin" ]]; then
    cp "$PORTRAIT_MODEL_DIR/PortraitClub.bin" "$portrait/"
  fi
  # Optional Motion comparison requires a launch-inferred zone estimate.
  if [[ -s "$PORTRAIT_MODEL_DIR/ClubDelivery.json" && -s "$portrait/PortraitZone.bin" ]]; then
    cp "$PORTRAIT_MODEL_DIR/ClubDelivery.json" "$portrait/"
  fi
  # Historical spin and delivery estimates remain separate from gameplay.
  if [[ -s "$PORTRAIT_MODEL_DIR/PortraitShadow.bin" && -s "$portrait/PortraitZone.bin" ]]; then
    cp "$PORTRAIT_MODEL_DIR/PortraitShadow.bin" "$portrait/"
  fi
fi

# This private kit must be explicitly requested independently of regular club
# research. Purge it on incremental builds when the experiment is switched off.
study=(HorizontalDenseBall.bin HorizontalPrecisionNet.bin PortraitDenseBall.bin
       PortraitPrecisionNet.bin StudySpin.json StudyFlight.json)
for file in "${study[@]}"; do rm -f "$target/$file"; done
if [[ "${DIMPLE_STUDY:-NO}" == YES ]]; then
  if [[ "${SWINGSCOPE_EXPERIMENTS:-NO}" != YES ]]; then
    echo "error: DIMPLE_STUDY requires SWINGSCOPE_EXPERIMENTS=YES for club tracking."
    exit 1
  fi
  kit="${DIMPLE_STUDY_DIR:-$SRCROOT/../private/study}"
  for file in "${study[@]}"; do
    if [[ ! -s "$kit/$file" ]]; then
      echo "error: Incomplete Dimple study kit. Missing $file."
      exit 1
    fi
  done
  for file in "${study[@]}"; do cp "$kit/$file" "$target/$file"; done
fi
