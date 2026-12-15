#!/bin/bash
# Build an offline player with the project's exact Unity Editor version.
set -eu
cd "$(dirname "$0")"
version=$(awk '/^m_EditorVersion:/ {print $2}' ProjectSettings/ProjectVersion.txt)
editor=${UNITY_EDITOR:-"/Applications/Unity/Hub/Editor/$version/Unity.app"}
if [[ "$editor" == *.app ]]; then editor="$editor/Contents/MacOS/Unity"; fi
case "${1:-}" in
  web) target=WebGL; method=Web ;;
  tour) target=StandaloneOSX; method=Tour ;;
  mac) target=StandaloneOSX; method=Mac ;;
  sim) target=iOS; method=Simulator ;;
  ios) target=iOS; method=Export ;;
  *) echo "Usage: bash Unity/build.sh mac|ios|sim|tour|web" >&2; exit 2 ;;
esac
if [[ ! -x "$editor" ]]; then
  echo "Set UNITY_EDITOR to the Unity $version .app or executable." >&2
  exit 1
fi
mkdir -p Logs
log="$PWD/Logs/build-$target.log"
echo "Building $target. Log at $log"
if ! "$editor" -batchmode -quit -projectPath "$PWD" -buildTarget "$target" \
  -executeMethod "SwingScope.CoveBuild.$method" -logFile "$log"; then
  tail -40 "$log" >&2
  exit 1
fi
grep -F "Range built for $target at " "$log"
