# SwingScope recorder

This prototype records one swing at a time and pairs it with a manually entered launch monitor reading. The iPhone app and Mac Catalyst replay use the same video analysis code. Estimates are experimental. Physical iPhone calibration and real shot accuracy remain unverified.

## Try it

Open `SwingScope.xcodeproj` in Xcode with the iOS 17 or newer SDK. Choose the SwingScope scheme and an iPhone simulator or My Mac (Mac Catalyst) and run. The checked-in project needs no generator or package downloads. For live recording, select a signing team under Signing & Capabilities, connect an unlocked development iPhone and run on the phone.

Choose **Outdoor iron**, **Indoor drive** or **Practice swing**. Leave the default markers in place for a reference run. Press **Lock alignment** and **Run replay**. Inspect **Frames** to step through the track, then **Save** and reopen it from **Shots**. Move the arrow and repeat to see how target choice changes the reported direction. Reset alignment from the example menu.

The private evaluation packages include the trained detector. A source checkout without `Fixtures/BallNet.bin` supports capture, playback, alignment and export in collection mode. It withholds estimates. To enable detection, train a checkpoint following the repository's docs/VISION.md. In that Python environment on macOS, run from the repository root before rebuilding the app.

```sh
python -m pip install 'coremltools==9.0' 'protobuf==5.29.5'
python -m vision.ios_export private/rig/ball.pt iOS/Fixtures
```

The exporter checks a sample against PyTorch. Keep the local weights and real recordings out of Git. The three included 240 fps clips are synthetic. Their JSON files supply camera parameters and alignment only. To make another replay, use FFmpeg with libx264 and run `python -m vision.ios_fixture path/to/synthetic.npz private/replay` from the repository root.

## Record a paired shot

1. Place the phone on a stable support behind the ball, with the top edge to the left, on a level hitting surface. Keep the entire setup clear of the swing. Use bright light. Select **Use camera** and grant access. The app requests the rear wide camera at 240 fps or falls back to 120 fps on compatible devices.
2. Tap **Lens / tee**. Measure the lens center above the hitting surface in cm and the gap from the surface to the bottom of the ball in mm. Enter zero for a ball on the mat. Check the suggested white ring and drag it to the center of the resting ball.
3. Place the arrow on a visible point on the ground along your intended target line. The aim sensitivity is the direction change for a two-pixel arrow error. It excludes other calibration errors. Lock alignment, then **Record swing**. Stop after one swing or wait for the eight-second limit. Realign after any phone movement.
4. Verify the player code and actual club for each swing, particularly when players share a session. Pair by monitor shot ID. Record the environment, outcome, source of spin and normalization status. Leave unavailable readings blank. Save practice swings, failed tracks and monitor misses so coverage can be evaluated.
5. Use **Export shot** to share the silent movie and metadata. Each recording is stored locally in Documents/SwingScope under a unique ID. The movie is swing.mov. The shot.json file stores setup, requested capture format, initial exposure and ISO, available timestamps, tracking results, reference fields and errors. Use only footage you have permission to collect.

## Interpretation and tests

The solver uses gravity, field of view and entered heights to intersect rays with a level plane. It fits launch speed in mph, elevation and signed direction in degrees (positive right) from detected ball positions, apparent size and sample times. The experimental learned correction is disabled. Spin fields are references only. A weak track, high aim sensitivity or detected tilt change can suppress a reading. Yaw and translation can go unnoticed. Live lens distortion and sensor readout are assumed zero. Check timing gaps, exposure and device orientation on hardware before using any result.

Run from this directory using an installed simulator name. To regenerate project files after changing project.yml, use XcodeGen.

```sh
xcodebuild -project SwingScope.xcodeproj -scheme SwingScope \
  -destination 'platform=iOS Simulator,name=iPhone 18 Pro' \
  -parallel-testing-enabled NO test
```

Tests cover pose, a moving and stationary ball, dropped observations, video writing and timing, reference validation, replay and the save flow. With the detector installed, both simulated strikes must fall within 3 mph and 1.5 degrees of their rendered values. The practice swing must produce no reading. These are regression checks on three examples. For real validation, compare manual centers and detector tracks on identical paired clips, hold out players and venues, and report coverage alongside errors separately indoors and outdoors.
