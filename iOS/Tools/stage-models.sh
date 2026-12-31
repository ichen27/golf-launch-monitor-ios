#!/bin/bash
# Stage only current private exports. Keep verification outside the iOS bundle.
set -eu
if [[ "${PLATFORM_NAME:-}" == iphoneos && "${SWIFT_OPTIMIZATION_LEVEL:-}" == -Onone ]]; then
  echo "warning: Live camera scans can expire before Dimple arms. Use the project default -O for phone testing."
fi
: "${TARGET_BUILD_DIR:?}" "${UNLOCALIZED_RESOURCES_FOLDER_PATH:?}" "${SRCROOT:?}"
resources="$TARGET_BUILD_DIR/$UNLOCALIZED_RESOURCES_FOLDER_PATH"
python3 -IB "$(dirname "$0")/stage_current.py" "$SRCROOT" "$resources"
if [[ -z "${DIMPLE_FLIGHT_DETECTOR:-}" && "${PLATFORM_NAME:-}" == "iphoneos" ]]; then
  echo "warning: Missing DIMPLE_FLIGHT_DETECTOR. Live regulation shots will have no 3D reading."
fi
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
