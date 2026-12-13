# SwingScope recorder

This prototype records one swing at a time and pairs it with a manually entered launch monitor reading. The iPhone app and Mac Catalyst replay use the same video analysis code. Estimates are experimental. Physical iPhone calibration and real shot accuracy remain unverified.

## Game modes

Choose **Range** for the [driving range](../docs/RANGE.md), **Play a Course** for [Pebble Beach](../docs/PEBBLE.md) or **Closest to the Pin** for a target challenge. Tap a yardage on the map and try to beat your best on-green landing at that pin. All three modes run offline. **Hit shot** uses a club preset without requiring any models. Choose **Record swing** for camera input or an example clip. Save a complete reading to see the shot on the map. The app keeps incomplete readings and their clips in history.

The **…** menu lets you review shots, save and exit, or finish. Open **Sessions** to resume unfinished games, see a scorecard or range summary and watch or export a shot. Live shots keep the original video. Presets and manual launches get a labeled simulated flight movie. See [how to connect a new map and how shots are stored](../docs/GAME-SESSIONS.md).

## Try it

Open `SwingScope.xcodeproj` in Xcode with the iOS 17 or newer SDK. Choose the SwingScope scheme and an iPhone simulator or My Mac (Mac Catalyst) and run. The checked-in project needs no generator or package downloads. For live recording, select a signing team under Signing & Capabilities, connect an unlocked development iPhone and run on the phone.

Choose **Range → Record swing**. Open the **Outdoor iron** menu. Choose a regular shot, **Practice swing**, **Dotted drive**, **Foam iron** or **Dotted foam**. Leave the default markers in place for a reference run. Press **Lock alignment** and **Run replay**. Inspect **Frames** to step through the track, then **Save** and reopen it from **… → Review shots**. Move the arrow and repeat to see how target choice changes the reported direction. Reset alignment from the example menu.

For **Foam at Home**, replay **Foam iron** or **Dotted foam** and tap **Flight** to inspect the simulated regulation shot. Switch between side and top views and scrub to first landing. Scroll down in results for the original foam launch. In live mode tap **Regulation** beside Align shot, select **Foam**, enter the material, mass and diameter and tap **Apply**. The app remembers this live profile. The replay clips use a fixed 9 g EVA ball. [Assumptions, errors and training](../docs/FOAM.md).

**Automatic spin** tries to match surface rotation across multiple windows of high-speed video. Dots can help. For regulation balls, an inconclusive match uses a [labeled estimate](../examples/ios/automatic-spin.png) from historical launches within the training bounds. A weak track or unsupported launch can leave both fields unavailable. For foam balls, only accepted optical rotation is shown in the foam reading. The separate regulation projection estimates its own spin, with or without that input.

## Enable inference

The private evaluation packages include the trained detector, spin models and foam conversion model. A source checkout without `Fixtures/BallNet.bin` supports capture, playback, alignment and export in collection mode. It withholds estimates. To enable detection, train a checkpoint following the repository's docs/VISION.md. In that Python environment on macOS, run from the repository root before rebuilding the app.

```sh
python -m pip install 'coremltools==9.0' 'protobuf==5.29.5'
python -m vision.ios_export private/rig/ball.pt iOS/Fixtures
```

The exporter checks a sample against PyTorch. For spin, train [SpinNet](../docs/MOTION.md) and provide a local launch monitor CSV in the format used by evaluate.py. For foam projection, train the paired model with either the default flight coefficients below or your own calibrated coefficients by appending `--flight private/model.json`.

```sh
python -m vision.ios_spin private/motion/spin.pt private/shots.csv iOS/Fixtures/SpinModels.json
python -m vision.foam iOS/Fixtures/FoamModel.json private/foam-report.json
```

Rebuild after export. Keep local weights and real recordings out of Git. The six included 240 fps clips are synthetic. Their JSON files supply camera parameters and alignment only. To make another replay, use FFmpeg with libx264 and run `python -m vision.ios_fixture path/to/synthetic.npz private/replay` from the repository root.

## Record a paired shot

1. Place the phone on a stable support behind the ball, with the top edge to the left, on a level hitting surface. Keep the entire setup clear of the swing. Use bright light. Select **Use camera** and grant access. The app requests the rear wide camera at 240 fps or falls back to 120 fps on compatible devices.
2. Tap **Lens / tee**. Measure the lens center above the hitting surface in cm and the gap from the surface to the bottom of the ball in mm. Enter zero for a ball on the mat. Check the suggested white ring and drag it to the center of the resting ball.
3. Place the arrow on a visible point on the ground along your intended target line. The aim sensitivity is the direction change for a two-pixel arrow error. It excludes other calibration errors. Lock alignment, then **Record swing**. Stop after one swing or wait for the eight-second limit. Realign after any phone movement.
4. Verify the player code and actual club for each swing, particularly when players share a session. Pair by monitor shot ID. Record the environment, outcome, source of spin and normalization status. Leave unavailable readings blank. Save practice swings, failed tracks and monitor misses so coverage can be evaluated.
5. Use **Export shot** to share the silent movie and metadata. Each recording is stored locally in Documents/SwingScope under a unique ID. The movie is swing.mov. The shot.json file stores setup, requested capture format, initial exposure and ISO, available timestamps, tracking results, reference fields and errors. Use only footage you have permission to collect.

## Interpretation and tests

The solver uses gravity, field of view and entered heights to intersect rays with a level plane. It fits launch speed in mph, elevation and signed direction in degrees (positive right) from detected ball positions, apparent size and sample times. The experimental learned correction is disabled. Manual reference fields remain independent of automatic readings. A weak track, high aim sensitivity or detected tilt change can suppress a reading. Yaw and translation can go unnoticed. Live lens distortion and sensor readout are assumed zero. Check timing gaps, exposure and device orientation on hardware before using any result.

Run from this directory using an installed simulator name. To regenerate project files after changing project.yml, use XcodeGen.

```sh
xcodebuild -project SwingScope.xcodeproj -scheme SwingScope \
  -destination 'platform=iOS Simulator,name=iPhone 18 Pro' \
  -parallel-testing-enabled NO test
```

Tests cover pose, a moving and stationary ball, dropped observations, video writing and timing, reference validation, replay and the save flow. With the detector installed, both simulated strikes must fall within 3 mph and 1.5 degrees of their rendered values. The practice swing must produce no reading. Additional tests exercise dotted and plain shots, fallback selection, ball dimensions, projection and saved history. Numerical parity tests with weights installed target the evaluation checkpoints. Retraining or changing the flight calibration can change these values. For real validation, compare manual centers and detector tracks on identical paired clips, hold out players and venues, and report coverage alongside errors separately indoors and outdoors.
