# Swing motion in portrait replay

Open **Sessions → Clips → Play swing** on an upright 240 fps Behind recording. **Tracer** starts on. As the movie opens, the player loads the ball and clubhead paths and looks for the golfer and shaft on the device. This can take several seconds. If the first playback passed the action before the overlay was ready, an untouched replay returns to the swing once. Turn off **Tracer** to hide all four layers and stop pending motion analysis.

Tap **Motion** for frame inspection and the setup shaft guide. The arrows step through the samples. **Contact** selects the camera sample nearest the estimated strike when enough evidence exists. Tap the shaft and wrist readout to see the sample counts, projected angles and timing window. Tap **Motion** again to close the inspector and keep the tracers.

Replay observations stay in memory while the player is open. They leave the recorded analysis, trigger, score and camera calibration unchanged. With no reliable ball path, a timed capture can still show a visible pre-impact clubhead and body. Manually kept videos without an impact time can show pose points when exactly one person has a clear torso and lower body in view. No contact or score is assigned to those videos.

On eligible swings, [Motion estimates](PORTRAIT-MOTION-PREDICTION.md) compare attack and strike location against the original reading. The optional earlier-range comparison also reports speed, loft and spin.

## What the camera supports

| Layer | Evidence | What to look for |
| --- | --- | --- |
| Ball | Existing portrait detector and launch fit | Follow the first moving ball marks. The camera sees only the start of flight. |
| Clubhead | Existing learned pre-impact locator and motion tracker | Solid path segments use observed points. Dashed path segments join gaps and cannot confirm contact. |
| Shaft | Local contrast on both sides of a line near the head, constrained by a wrist when available | Yellow follows visible shaft segments. A dashed white line extends the setup shaft after three consistent frames. Angles measure the projection from vertical in the video. |
| Body | Apple Vision body pose with golfer selection and confidence checks | Mint marks show detected joints. Wrist speed uses matching wrists over 25–55 ms. Shoulder and hip changes each start at their first usable line. |
| Impact | Extrapolation of the first three departing ball centers, checked against a close, approaching clubhead | A white ring highlights an approximate review window. A head velocity is shown only if consecutive observations support it. |

The app samples about every 42 ms from 1.65 seconds before to 0.48 seconds after an existing impact or trigger frame. It reads every camera frame within eight frames on either side of that anchor. Without a time anchor, the app samples up to 144 frames across the movie. Movie timestamps and the upright 540 × 960 working grid keep the overlays aligned with the original 1080 × 1920 movie. Blanks indicate insufficient evidence. A high count of detections does not prove that every joint or shaft is correct.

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

With a saved Behind analysis, run **RecorderTests/testOptionalSavedPortraitReplay** to check automatic tracking, hiding and restoring Tracer, and opening the inspector. With the optional study fixtures installed, run **RecorderTests/testOptionalPortraitAutoRange** to check stepping, inspecting readings, closing the inspector and returning to the archive. A fixture without a golfer should leave pose readings blank.

For accuracy work, freeze the [field protocol](PORTRAIT-FIELD.md) before recording. Include missed attempts and non-shot controls. Label visible wrists and shaft segments independently on held-out video. Check event timing against a synchronized reference. Compare the current scorer and any proposed replacement on the same attempts, split by session and golfer. Keep model fitting, threshold selection and evaluation separate.
