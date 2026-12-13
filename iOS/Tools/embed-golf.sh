#!/bin/bash
# The framework and its data must come from the same Unity export.
set -eu
app="$TARGET_BUILD_DIR/$WRAPPER_NAME"
framework="$app/Frameworks/UnityFramework.framework"
source_dir="${GOLF_PLAYER_DIR:-$SRCROOT/../Unity/Builds/Player}"
if [[ "$PLATFORM_NAME" == iphonesimulator ]]; then
  source_dir="${GOLF_SIMULATOR_DIR:-$SRCROOT/../Unity/Builds/SimulatorPlayer}"
fi
if [[ "$PLATFORM_NAME" == macosx || "${SWINGSCOPE_WEB_ONLY:-NO}" == YES ||
      ( "$PLATFORM_NAME" == iphonesimulator && ! -d "$source_dir" ) ]]; then
  if [[ -d "$framework" ]]; then rm -rf "$framework" "$app/Data"; fi
  exit 0
fi
if [[ ! -x "$source_dir/UnityFramework.framework/UnityFramework" || ! -f "$source_dir/Data/globalgamemanagers" ]]; then
  echo "error: Run bash iOS/Tools/build-golf.sh first, or explicitly set SWINGSCOPE_WEB_ONLY=YES for a WebGL build."
  exit 1
fi
mkdir -p "$framework" "$app/Data"
rsync -a --delete --exclude Headers --exclude Modules --exclude _CodeSignature "$source_dir/UnityFramework.framework/" "$framework/"
rsync -a --delete "$source_dir/Data/" "$app/Data/"
if [[ "${CODE_SIGNING_ALLOWED:-YES}" == YES ]]; then
  if [[ -d "$framework/Frameworks/UnityRuntime.framework" ]]; then
    /usr/bin/codesign --force --sign "${EXPANDED_CODE_SIGN_IDENTITY:--}" --timestamp=none "$framework/Frameworks/UnityRuntime.framework"
  fi
  /usr/bin/codesign --force --sign "${EXPANDED_CODE_SIGN_IDENTITY:--}" --timestamp=none "$framework"
fi
