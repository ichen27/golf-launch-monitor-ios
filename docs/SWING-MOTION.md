# Swing motion in portrait replay

Open **Clips → Play swing** on a tracked, upright 240 fps shot. Wait for the club and ball paths to load. Tap **Motion** to analyze the saved video on the device. This can take several seconds. Tap again to cancel. The arrows step through the sampled frames. **Contact** selects the camera sample nearest the estimated strike when enough evidence exists. Tap the shaft and wrist readout to see the sample counts, projected angles and timing window.

This is an optional second pass. It never changes the saved analysis, trigger, score, trajectory, physics, or camera setup. It runs on demand and keeps the result only while the replay is open. Horizontal replays and movies without a usable portrait trace keep the normal player.

On eligible swings, [Motion estimates](PORTRAIT-MOTION-PREDICTION.md) compare attack and strike location against the original reading. The optional earlier-range comparison also reports speed, loft and spin.

## What the camera supports

| Layer | Evidence | What to look for |
| --- | --- | --- |
| Ball | Existing portrait detector and launch fit | Follow the first moving ball marks. The camera sees only the start of flight. |
| Clubhead | Existing learned pre-impact locator and motion tracker | Solid path segments use observed points. Dashed path segments join gaps and cannot confirm contact. |
| Shaft | Local contrast on both sides of a line near the head, constrained by a wrist when available | Yellow follows visible shaft segments. A dashed white line extends the setup shaft after three consistent frames. Angles measure the projection from vertical in the video. |
| Body | Apple Vision body pose with golfer selection and confidence checks | Mint marks show detected joints. Wrist speed uses matching wrists over 25–55 ms. Shoulder and hip changes each start at their first usable line. |
| Impact | Extrapolation of the first three departing ball centers, checked against a close, approaching clubhead | A white ring highlights an approximate review window. A head velocity is shown only if consecutive observations support it. |

The app samples about every 42 ms from 1.65 seconds before to 0.48 seconds after the existing impact frame. It reads every camera frame within eight frames on either side of that anchor. Movie timestamps and the upright 540 × 960 working grid keep the overlays aligned with the original 1080 × 1920 movie. Blanks indicate insufficient evidence. A high count of detections does not prove that every joint or shaft is correct.

An image speed in pixels per second depends on framing and depth. A line angle cannot establish forward lean, physical swing plane, or 3D torso rotation. The underlying shot model still estimates face angle and strike location. An inferred reading can be sensitive to club selection. The contact window includes an allowance for frame timing and extrapolation. It has no independent timing calibration.

## Validation

Run the synthetic and geometry tests from the repository root with an available simulator and the [matching player export](../iOS/README.md#unity-graphics-in-swingscope).

```sh
xcodebuild -project iOS/SwingScope.xcodeproj -scheme SwingScope \
  -destination "platform=iOS Simulator,id=$SIMULATOR_ID" \
  -only-testing:SwingScopeTests/SwingBodyTests \
  -only-testing:SwingScopeTests/SwingImpactTests \
  -only-testing:SwingScopeTests/SwingMotionTests \
  -only-testing:SwingScopeTests/SwingShaftTests test
```

With the optional study fixtures installed, run the **RecorderTests/testOptionalPortraitAutoRange** UI test to check switching Motion on, stepping, inspecting readings, switching it off and returning to the archive. A fixture without a golfer should leave pose readings blank.

For accuracy work, freeze the [field protocol](PORTRAIT-FIELD.md) before recording. Include missed attempts and non-shot controls. Label visible wrists and shaft segments independently on held-out video. Check event timing against a synchronized reference. Compare the current scorer and any proposed replacement on the same attempts, split by session and golfer. Keep model fitting, threshold selection and evaluation separate.
