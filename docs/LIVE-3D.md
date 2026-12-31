# Live 3D capture

Use the [current environment and model settings](ENVIRONMENTS.md). The mixed model in [build 122141](NATIVE-SWEEP.md) is deprecated.

Automatic **Regulation** play uses one launch estimator for Behind, Trail and Lead in Range, course play, challenges and Shot Lab. This is a field-test implementation. Synthetic accuracy, a successful setup and simulator tests cannot establish accuracy on real shots. Check the device build and actual saved evidence before collecting a long session.

## First field session

1. Choose **Range**, **Regulation**, the actual club and a position below. Use a fixed stand clear of the swing and ball path. Start in good light. Keep the phone still from calibration through the last shot.
2. For calibration, place **one white regulation ball directly on the level hitting surface, without a tee**. Keep its rim visible. Move the box or tap the ball if needed. Wait for six stable measurements. On Behind, confirm **Use height and align target**. On the sides, check that the displayed height came from the ball. Record the source and height. If it fails, record the reason before choosing a different height method.
3. Select **Align target**. Mark two widely separated points along a straight mat edge parallel to play, starting near the ball and moving toward the target. A short line amplifies tapping error. **Check mat edges** is optional. Accept the preview only if both edges follow the intended strip. A rejected preview preserves the marked line. Set the actual tee gap for the shot after calibration. Use zero for a ball on the mat.
4. Start the session. Wait for the ready indication before each swing. After one real shot, confirm that the attempt and its video or burst were saved. Preserve no-reads. Run one block per position and repeat setup whenever the phone moves.

| Position | Placement | Evidence |
| --- | --- | --- |
| Behind | Upright behind the golfer. Include the feet, ball, top of swing and early flight. | Full-swing movie and camera metadata, with a separate launch result. Swing motion, contact and timed departure must agree for scoring. |
| Trail | Behind the ball and to the right when facing the target. Turn the phone’s top edge left. Frame the club and outgoing ball. | Buffered Main movie. The impact marker is tied to the original presentation timestamps. |
| Lead | [1× Main](LEAD-MAIN.md), top edge left, level and about 47° down. Keep the ball near the guide, with space for the approach and exit. | The regulation burst includes native 1920 × 1080 luma with original timestamps and a separate 960 × 540 tracking grid. Check movie and burst availability independently. |

Use the [attempt sheet](../examples/benchmark/live-3d-attempts.csv) and [field session audit](FIELD-LIVE-3D.md) to separate missing recordings, no-reads and scored shots. For a first comparison, try five 7-iron shots and five driver shots per position, plus one practice swing without contact in each setup. Keep the same target and lighting across the three blocks. Then repeat a subset under dimmer light. Note each attempted swing in order, including missed captures, extra triggers and absent TrackMan reads. Save the original TrackMan export with timestamps, units and shot numbers. Keep measured reference values separate from Dimple inputs.

Report attempts, triggers, saved recordings, resolved launches, scored flights and matched reference pairs **for each position**. Report false triggers on the practice swings separately. For matched shots compare speed in mph, vertical and horizontal launch angles in degrees, spin in rpm and carry in yards. Check horizontal sign conventions. Give each metric its own sample count, signed bias and mean absolute error. A short session tests collection and identifies failures. Keep any future accuracy benchmark separate from model tuning.

## Measurement path

- Ball setup uses known diameter, camera intrinsics, gravity and a stationary silhouette seen on Main at 240 fps. AR mat scan, dual-lens setup and explicitly entered height remain distinct sources. A verified scan supplies the calibrated Main geometry. Manual height uses the current pose and focal length. There is no simultaneous stereo flight capture.
- The position-specific trigger locates an event. [LiveBall3D](../iOS/App/LiveBall3D.swift) uses the unrotated sensor view, actual frame times, row timing and up to 24 post-event frames. Movie decoding and Lead normalize video-range luma to full range only for model input. A pre-impact silhouette can refine the resting center. Conflicting evidence blocks launch.
- [FlightDetector](NATIVE-DETECTOR.md) supplies observed ball centers and size evidence. [AirborneTrack](../iOS/Core/AirborneTrack.swift) fits initial 3D velocity and impact time under gravity. At least four consistent moving observations are required. A track may remain tentative due to depth, timing, size or angular uncertainty. The target frame has its origin on the mat under the resting ball. Axes are downrange, right and up in meters.
- Spin is normally estimated separately. Marked-ball optical measurements require supported imagery. Trail’s former optical ranker is deprecated. Its marked-ball mode now saves the launch without a spin score. The physics engine projects the remaining flight and carry. A short launch observation cannot measure the landing location.
- [SwingReconstruction](../iOS/App/SwingReconstruction.swift) reuses the saved 3D result and attempts clubhead, grip, shaft and body reconstruction after capture. Missing joints or club observations can leave partial tracks, especially in close-ups. These review estimates do not supply missing launch values.

## Build and audit

[Model staging](../iOS/Tools/stage-models.sh) takes `DIMPLE_FLIGHT_DETECTOR` and places the selected private `FlightDetector.json` at the bundle root. Behind checks a physical departure after a stable lock, swing motion and timed flight evidence. Trail uses contrast and disk geometry at address. The old RTX trigger and BallNet packs are deprecated. Ultra Wide Lead requires its own verified detector. Scoring also needs spin and flight resources. Missing assets can block setup or produce a no-read.

Look for `ball-3d-v1.json` beside the Behind clip, `analysis.live3D` in shot metadata, or `live3D` in Lead’s `capture.json` beside `frames.gray`. Check shot identity, position, calibration source, detector digest, event clock, observations and issue. Review writes `swing-3d-v1.json` when usable evidence exists. A failed trigger or interrupted write may leave video only or no recording. **Record only** provides continuous collection independently of shot detection.

A failed native launch never selects a legacy launch regressor for scoring. Historical results remain reviewable. Older specialty models and foam translation are excluded from current builds.


### Check the installed detector

With the private weights staged, run
`SwingScopeTests/LiveBall3DTests/testBundledBallDetectorThroughSavedLaunchInEveryPosition`
on the simulator. This fixture exercises the actual app bundle, a six-sample
ball report, a new pre-impact silhouette, 240 fps luma frames, the launch
fit, JSON round trip and replay binding. It checks one 26 m/s launch at
22° elevation and one stationary ball in each position. Missing weights
skip this check in a source-only checkout. A skipped check does not qualify
a device build. The fixture uses an ideal pinhole projection and known
timing. It cannot measure the live trigger, camera blur or real shot error.
