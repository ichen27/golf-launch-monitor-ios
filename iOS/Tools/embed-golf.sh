#!/bin/bash
# The framework and its data must come from the same Unity export.
set -eu
app="$TARGET_BUILD_DIR/$WRAPPER_NAME"
framework="$app/Frameworks/UnityFramework.framework"
case "$PLATFORM_NAME" in
  iphonesimulator)
    source_dir="${GOLF_SIMULATOR_DIR:-$SRCROOT/../Unity/Builds/SimulatorPlayer}"
    target=sim
    platform=IOSSIMULATOR ;;
  iphoneos)
    source_dir="${GOLF_PLAYER_DIR:-$SRCROOT/../Unity/Builds/Player}"
    target=ios
    platform=IOS ;;
  macosx)
    # Catalyst supports the recorder and archive only.
    exit 0 ;;
  *) echo "error: Unsupported golf player platform $PLATFORM_NAME" >&2; exit 1 ;;
esac

if [[ ! -x "$source_dir/UnityFramework.framework/UnityFramework" ||
      ! -s "$source_dir/Data/globalgamemanagers" ||
      ! -s "$source_dir/Data/level0" || ! -s "$source_dir/Data/level1" ]]; then
  echo "error: SwingScope requires Unity for $PLATFORM_NAME. Run bash iOS/Tools/build-golf.sh $target from the repository root." >&2
  exit 1
fi
if ! xcrun vtool -show-build "$source_dir/UnityFramework.framework/UnityFramework" |
    grep -Eq "^[[:space:]]*platform[[:space:]]+$platform$"; then
  echo "error: UnityFramework does not match $PLATFORM_NAME. Run bash iOS/Tools/build-golf.sh $target." >&2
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
