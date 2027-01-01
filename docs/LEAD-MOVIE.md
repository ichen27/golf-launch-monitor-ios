# Replay a continuous Lead recording in the app

Use [LeadMovieTests](../iOS/Tests/LeadMovieTests.swift) to ask how often Play locks onto the ball, detects a departure and returns a launch. The test starts at the first video sample, processes every frame in presentation order and keeps the same `StrikeProcessor` throughout. A review-only event never counts as a launch. Match predictions to reviewed swings and TrackMan **after freezing the completed log**.

## Input and registration

Use an original, untrimmed [Lead horizontal 1× Main](LEAD-MAIN.md) continuous take. The private input directory must contain `swing.mov` and the accompanying `capture.json`. No marker, cut list, per-shot adjustment or reference file goes into the test. The reader requires a single 1920 × 1080 video track at nominal 240 fps, a regulation ball, lens and tee heights, gravity, an address zone and two ordered target marks.

The test applies one manual setup throughout. It uses the recorded zone center, Play’s current zone radius and projected ground boundary, then lets the tracker find the ball. A legacy Main recording without lens metadata must identify the back camera and provide a compatible focal length. The fallback assumes a centered principal point. Confirm the original lens independently. A mount-change warning stays in the log. This replay cannot reconstruct motion or exposure changes between frames.

## Run in a dedicated simulator

Prepare the [private field build](../iOS/README.md#enable-inference) and export its two model directory settings. Use the same settings as on the phone. The standard project requires a matching Unity simulator export. Build it with `bash iOS/Tools/build-golf.sh sim` if absent. Use the shared build queue on a shared build host.

From the checkout root, set `TAKE` to the absolute input directory and `RESULT` to a **new** absolute output directory whose parent already exists. Set `DEVICE` to the chosen iPhone simulator identifier. Keep the input and output private. The following example uses `jq` to write the optional request safely with spaces in paths.

```sh
mkdir -p private/lead-movie
jq -n --arg input "$TAKE" --arg output "$RESULT" \
  '{input:$input, output:$output, acknowledgeArchivedPose:false, saveBurstLimit:0}' \
  > private/lead-movie/request.json

bash iOS/Tools/build-play.sh iphonesimulator test -project iOS/SwingScope.xcodeproj -scheme SwingScope \
  -configuration Debug -destination "platform=iOS Simulator,id=$DEVICE" \
  -jobs 2 -parallel-testing-enabled NO -test-timeouts-enabled NO \
  'SWIFT_ACTIVE_COMPILATION_CONDITIONS=DEBUG DIMPLE_LEAD_MOVIE' \
  SWIFT_OPTIMIZATION_LEVEL=-O ENABLE_TESTABILITY=YES \
  -only-testing:SwingScopeTests/LeadMovieTests
```

The request lives under the checkout containing the test source, including when testing a private staged copy. Only a Debug simulator build with `DIMPLE_LEAD_MOVIE` compiles the archive diagnostic. Without the request, the movie test skips. Remove the request when finished. Ordinary builds, including every phone build, omit the diagnostic.

- **Default run.** Leave `acknowledgeArchivedPose` false or omit it. Play applies the production alignment gate to every frame. When the recorded pose fails, the test verifies zero armed updates, bursts and review events. An unarmed recording tells us nothing about the launch solver’s accuracy.
- **Archived pose diagnostic.** For a second run on an old, out-of-range mount, choose a fresh output path and explicitly set `acknowledgeArchivedPose` to true. Only this processor, recording ID and fixed pose can acknowledge the failed alignment check. All actual angles, target marks, trigger evidence, timing checks, downstream gates and launch fitting stay unchanged. Report this separately from normal Play results.
- **Storage.** The default saves no frame files. Set `saveBurstLimit` from 0 through 48 to save the first requested number of committed bursts under `bursts/<id>`. Allow roughly 105 MiB per full burst for both sensor and trigger grids. Every event remains in the log regardless of the cap.

## Read the evidence

`live.jsonl` starts with `setup`, followed by time-ordered `state`, `gap`, `review`, `burst` and `progress` rows. Frames start at one. `pts` is the current movie time in seconds. On a burst, `event` is the measured first departure frame and `pts` is the later commit time. State transitions use the app’s throttled preview updates. Each burst preserves the native measurement, airborne observations, launch or null, replay, estimated spin and available flight outcome.

Verify a passing test and the final `summary` before [scoring the frozen replay](LEAD-REPLAY-SCORE.md). Compare the frame count, gaps, native coverage, save failures and model fingerprint. Keep no-reads and unmatched events in the denominators.

`sensorSeconds` measures the cumulative sensor callback, including borrowed camera buffers, trigger scaling, tracking and commitment. `sensorFramesOverBudget` counts callbacks above 1/240 second. `maxSensorSeconds` records the longest. `decodeSeconds` measures waits for the reader, `analysisSeconds` the ball and replay solve, and `saveSeconds` optional burst exports. These elapsed times include scheduler delays. Decoder work may overlap other processing. The simulator waits for analysis before advancing, preserving sensor timestamps and cooldowns. It cannot establish device throughput, asynchronous save latency or how many frames a live camera might drop.

## First archived field comparison

One 25½-minute manual-height take contained 366,829 original frames and 32 reviewed TrackMan strokes. The recorded 39° tilt, 5.3° roll and mount warning prevent treating this as a live-device evaluation. These historical results predate the [field framing study](LEAD-MOUNTS.md). The standard guide refused that alignment. The simulator acknowledged the recorded pose for diagnosis only. The newer field build checks framing and scale separately when these angles qualify. Leave the exception off.

The controller processed the entire movie in order at original sensor timestamps. It found **25/32** reviewed strokes within 100 ms, missed seven and produced no duplicate triggers. There were five additional triggers. Reviewing those images showed two additional strikes and three apparent setup or movement events. Only one extra trigger returned a launch, on a visible strike. All five stay outside the paired accuracy results.

The current and candidate solvers used the same 30 automatically triggered windows. Re-decoding from the original video reproduced the timestamps and both luminance streams byte for byte. The linked field app reran shot processing on those windows and a short end-to-end replay from frame one. The trigger did not change. Reopening the saved results preserved all eligible flights.

| Result | Previous Play | Field trial |
| --- | ---: | ---: |
| Matched launches | 14/32 | 19/32 |
| Matched playable flights | 9/32 | 19/32 |
| Within 3 mph and 1.5° on both launch angles | 0/32 | 4/32 |
| Speed MAE, same 14 launches | 6.97 mph | 0.99 mph |
| Elevation MAE, same 14 launches | 0.71° | 0.79° |
| Direction MAE, same 14 launches | 3.53° | 3.49° |
| Carry MAE, same 9 flights | 14.06 yd | 3.72 yd |
| Lateral MAE, same 9 flights | 7.98 yd | 4.72 yd |
| Mean 2D first landing miss, same 9 flights | 16.44 yd | 6.55 yd |

The field trial combines the native ball classifier, stationary scale check and a real-only spin forest trained on 386 earlier range shots. The earlier spin forest would have supported only eight of the new launches. Training excluded the recorded session. On a separate intervening day, using reference launch inputs, both spin models returned estimates for 16 of 23 shots. Mean spin error fell from 1,784 to 972 rpm on those 16. The new prior covered four more shots.

Across the trial's 19 matched flights, mean absolute errors were 0.84 mph for speed, 0.72° for elevation, 3.16° for direction and 685 rpm for estimated spin. Spin axis MAE was 14.55° on 13 labeled pairs. Mean first landing miss was 4.18 yd across all 19. Landing uses the Euclidean separation of the app and TrackMan carry and lateral coordinates, excluding roll. The monitor's standard carry values are reference estimates. No physical landing positions were surveyed. The additional flights change the mix of shots. Use the shared subset for comparisons.

This is retrospective model selection on one setup. The controlled comparison holds trigger inputs fixed, ignores real device backpressure and does not establish performance with automatic setup or at a new mount. The field test should preserve all shots and aim references, including failed attempts.
