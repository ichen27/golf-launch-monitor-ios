#!/bin/bash
# Compile the same reader and features used by Dimple, without game and UI dependencies.
set -euo pipefail
cd "$(dirname "$0")/../.."
output="${1:?Pass the destination executable path}"
scratch="$(mktemp -d)"
trap 'rm -f "$scratch/Reader.swift"; rmdir "$scratch"' EXIT
{
  sed -n '/^struct Pixel:/,/^}/p' iOS/Core/Calibration.swift
  sed -n '1,/^  static func lead(/ { /^  static func lead(/!p; }' iOS/App/RTXCamera.swift
  echo '}'
  sed -n '/^actor RTXInference {/,/^  private struct Models/ { /^  private struct Models/!p; }
          /^  func burst(/,/^  }$/p
          /^  static func window(/,/^  }$/p' iOS/App/RTXCamera.swift
  echo '}'
} > "$scratch/Reader.swift"
xcrun swiftc -j 1 -num-threads 1 -O -whole-module-optimization "$scratch/Reader.swift" \
  iOS/Core/RTXTrigger.swift iOS/App/{SwingBody,BehindSwingMotion,BehindVideoModel}.swift \
  iOS/Tools/BehindVideoFeatures.swift -o "$output"
