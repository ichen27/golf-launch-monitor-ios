#!/bin/bash
# Build matching engine + data for the Swift host. Keep device and simulator
# exports separate so that building one never replaces the other.
set -eu
cd "$(dirname "$0")/../.."
build="$PWD/Unity/Builds"
case "${1:-ios}" in
  ios) project=iOS; platform=iOS; product=Release-iphoneos; dest=Player ;;
  sim) project=Simulator; platform='iOS Simulator'; product=Debug-iphonesimulator; dest=SimulatorPlayer ;;
  *) echo "Usage: bash iOS/Tools/build-golf.sh [ios|sim]" >&2; exit 2 ;;
esac
bash Unity/build.sh "${1:-ios}"
xcodebuild -jobs "${JOBS:-4}" -project "$build/$project/Unity-iPhone.xcodeproj" -scheme Unity-iPhone \
  -destination "generic/platform=$platform" -configuration "${product%%-*}" ARCHS=arm64 \
  -derivedDataPath "$build/DerivedData-$project" CODE_SIGNING_ALLOWED=NO build
out="$build/DerivedData-$project/Build/Products/$product"
mkdir -p "$build/$dest"
rsync -a --delete "$out/UnityFramework.framework" "$out/SwingScopeGolf.app/Data" "$build/$dest/"
