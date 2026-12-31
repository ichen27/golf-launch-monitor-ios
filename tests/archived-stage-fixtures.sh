#!/bin/bash
# Deprecated. Exercise historical file parsers on temporary regression fixtures only.
set -eu
: "${TARGET_BUILD_DIR:?}" "${UNLOCALIZED_RESOURCES_FOLDER_PATH:?}" "${SRCROOT:?}"
if [[ -n "${PLATFORM_NAME:-}" || -n "${XCODE_PRODUCT_BUILD_VERSION:-}" || -d "$SRCROOT/SwingScope.xcodeproj" ]]; then
  echo "Deprecated model fixtures cannot be used for an app build." >&2
  exit 1
fi
tools="$(dirname "$0")/../iOS/Tools"
export DIMPLE_PARSER_FIXTURE_ROOT="$SRCROOT"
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
# Delivery retains its on-device path for backward compatibility with club review.
rm -f "$target/Fusion.json"
python3 "$tools/stage_horizontal.py" "$SRCROOT" "$resources"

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
  # Optional Behind review classifier. Keep learned weights out of the
  # signed RTX manifest and out of source control.
  if [[ -f "$PORTRAIT_MODEL_DIR/BehindVideo.json" ]]; then
    python3 "$tools/stage_behind_video.py" "$PORTRAIT_MODEL_DIR/BehindVideo.json" "$portrait"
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

# Optional private three-position pack. Always purge a stale prior build when disabled.
python3 -B "$tools/stage_rtx.py" --resources "$resources"
