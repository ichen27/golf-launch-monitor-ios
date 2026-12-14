#!/bin/bash
# Keep study checkpoints out of normal builds and remove stale optional exports.
set -eu
: "${TARGET_BUILD_DIR:?}" "${UNLOCALIZED_RESOURCES_FOLDER_PATH:?}" "${SRCROOT:?}"
# Fixtures is an Xcode folder reference. Reject stray model exports before shipping.
while IFS= read -r -d '' path; do
  case "${path#"$SRCROOT/Fixtures/"}" in
    BallNet.bin|DenseBall.bin|PrecisionNet.bin|FoamModel.json|FoamExtended.json|SpinModels.json) ;;
    Replay.json|*/Replay.json|Replay.mov|*/Replay.mov|Preview.jpg|*/Preview.jpg|.DS_Store) ;;
    *) echo "error: Unexpected fixture $path. Keep research weights outside Fixtures."; exit 1 ;;
  esac
done < <(find "$SRCROOT/Fixtures" -type f -print0)
target="$TARGET_BUILD_DIR/$UNLOCALIZED_RESOURCES_FOLDER_PATH/Experimental"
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
