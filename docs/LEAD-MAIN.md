# Lead horizontal at 1× Main

New Lead recordings, rendered cameras, training and replay use the physical rear Main lens at 1920 × 1080, landscape, nominal 240 fps. A device that cannot deliver this format should report it as unavailable. Keep the [0.5× results](LEAD-RESULTS.md), recordings and temporal detector with their original lens and calibration. Cropping them cannot produce a Main benchmark. The other camera positions and stereo height measurement keep their own lens policies.

## On the phone

1. Open **Play → Shot Lab**. All Play modes use **Lead horizontal**. Mount the phone clear of the swing, slightly ahead of the ball, with its top edge to the left. Start at 47° down. The guide accepts 45–75° with roll within 1.5° of level.
2. Choose ball setup. Place **one white regulation ball directly on the mat** inside the guide. For rightward flight start about 37% across and 61% down the image. Mirror that horizontal position for leftward flight. Tap the ball if the camera misses it. Keep it still while the phone fits six stable outlines at native resolution. The app checks for multiple candidates and a useful image diameter (about 26–52 native pixels). Move the stand as directed if the ball looks too small or too large.
3. Once height locks, **swipe along a straight mat edge toward the target** or tap two points in order. Confirm the arrow. A ball provides scale but has no preferred heading. Use an edge parallel to the intended shot. Add a tee now if needed, set the actual gap and check that the approaching club and early flight both fit. Repeat setup after moving the phone. A tilt can invalidate the lock automatically. Turning around vertical or sliding the stand can evade the motion check.
4. Open **Sessions** and tap the play icon for a [tracked swing replay](LEAD-OVERLAY.md#on-the-iphone). When a companion movie is available, tap **Original** to watch it separately. Keep an attempt log including untriggered swings. Use **Record only** or **Camera Lab** for continuous clips when checking misses. Camera Lab's optional lower-resolution launch analysis is disabled for Lead. Use Shot Lab for measurements.

The [iOS guide](../iOS/README.md#lead-at-1-and-240-fps) covers installation and capture. Stage the approved private Main proposal detector with `DIMPLE_FLIGHT_DETECTOR` and the spin model with `DIMPLE_SPIN_MODEL`. A missing ball detector blocks scored Lead games and leaves Shot Lab available for recording. The experiment below does not replace these exports. A spin estimate is not a measurement of the ball's rotation.

## What gets measured

[Inspect the flight measurements](LEAD-OBSERVATIONS.md) for native ball and club tracks, shaft motion, attack angle, club path, launch and the limits of a single camera. Offline replay and burst reports preserve the underlying observations even when a metric estimate is unavailable.

The live trigger and proposals use a 960 × 540 image. The regulation Lead measurement pass refines ball and club observations on the original 1920 × 1080 brightness samples. Missing native evidence must not silently produce a native measurement. The preview, calibration and saved observations retain their existing coordinate grid. For either axis, `native = 2 × grid + 0.5` at pixel centers. Multiply lengths and focal lengths by two without the offset.

A saved native burst includes `capture.json`, the existing `frames.gray` and `frames-1080.gray`. Keep all three together. Check the layout, frame timestamps, lens, frame intrinsics and distortion correction state. At 42 frames the two luma streams consume about 109 MB before any companion movie. On device, check dropped frames, memory, thermal load and write time over a full session.

The optional [printed grid check](MAIN-GRID.md) is for engineering. It tests residual bending of the recorded image at the center and corners. It does not measure the rolling shutter clock. For a separate check of apparent ball size, the offline predictor fits six pre-departure contours directly on the original luma. Inspect `rest_diagnostic` for measured and predicted diameters, rejection reason and measured depth divided by setup depth. No prediction uses this ratio as a speed multiplier. A poor fit, a dirty or undersized ball, blur, focus, or bad setup geometry can all change the ratio.

## Synthetic camera

The [Main profile](../rust/lead/src/camera_main.rs) replaces the original pilot pose and projection in both the USD camera and the frame labels. It uses the December 20 video format's 70.65° horizontal field of view and a provisional centered rectilinear projection. The centered principal point, residual distortion, rolling readout and mount distribution still need independent measurement. Storm renders instantaneous frames. The separate rolling labels model row timing. Never score instantaneous images against those rolling labels.

The [delivery generator](LEAD-DELIVERIES.md) preserves the original swing groups and date splits. The early fit through December 15 keeps the December 20 and 22 sessions out of the physical fit. The matched run has 274 scenes, including 90 retained for diagnosis. In the other 184 the median projected ball diameter rose from about 13 pixels on the previous 540p grid to 35 on the Main 1080p grid. Excluding the impact tick, median projected outgoing samples fell from 10 to 6 and approaching head samples rose from 4 to 5. This comparison changes framing, lens and resolution together. It measures visibility before occlusion and tracking errors.

## Offline reproduction

Use stable Rust, native OpenUSD with Storm, FFmpeg and the authorized private [research inputs](LEAD-DELIVERIES.md#run-the-checks). Set `LEAD_EVIDENCE` to the research root, `LEAD_PACKAGE` to the reviewed NativeSweep package and `RUN` to a new absolute path. From the repository root run the following commands.

```sh
cd rust/lead
cargo test --locked -j 2
cargo build --release --locked -j 2 --bin lead
b="${CARGO_TARGET_DIR:-target}/release/lead"
RUNS="$LEAD_EVIDENCE/runs"
SHOTS="$LEAD_EVIDENCE/evidence-v1/shots.jsonl"
export LEAD_VARIANTS="$LEAD_PACKAGE/Variants"
mkdir "$RUN"
"$b" early "$RUNS" "$RUN/fit"
"$b" generate "$SHOTS" "$RUNS/dec29-04/folds.json" "$RUN/fit" \
  "$RUNS/lead-scenes-01" "$LEAD_PACKAGE" "$RUN/scenes"
"$b" capture "$RUN/scenes" "$RUN/captures" 4
"$b" train "$RUN" "$RUN/freeze"
```

To test a closer mount, repeat the same generation command with `generate-near` in place of `generate` and use a fresh output directory. This moves the simulated camera to 77.5% of its original distance from the setup origin with the same optics and aim. It preserves delivery groups, tee schedule and splits. Scene IDs gain a `-near` suffix. Keep both versions of the same swing in one split. The first pilot used only the standard mount.

Inspect the capture audit, class masks and `freeze/training.json`. This small review run uses four clips per head and split, plus perturbed synthetic trajectories for training. Keep its weights private. Freeze before opening real outcomes.

For the retrospective replay, set `FIELD` to a directory with the original December 20 Lead `swing.mov` and `capture.json`. Link the reviewed Lead input file as `markers.json`, the frame-rate study's inputs as `geometry.json` and its timestamps as `clocks.json`. Set `MATCHES` to that day's Shot-matches.csv and `BASELINE` to the study's report/Replays.csv. The reader verifies the pinned inputs. Only the final scoring command reads reference values.

```sh
"$b" replay "$RUN/freeze" "$FIELD" "$RUN/predictions.json"
"$b" score "$MATCHES" "$BASELINE" "$RUN/predictions.json" "$RUN/report.json"
```

For a new regulation Shot Lab burst, point `STRIKE_DIRECTORY` at the folder containing the native files. The experimental Rust model currently requires target-right motion, a saved setup and a departure trigger. It ignores saved launch estimates. This path is separate from the pinned December 20 benchmark.

```sh
"$b" burst "$RUN/freeze" "$STRIKE_DIRECTORY" "$RUN/burst.json"
```

## Calibrated training

Use the standard freeze above as a control. This example creates a second view from a **separate** Shot Lab setup. Choose a target-right development session. Keep evaluation sessions entirely outside scene generation. The OpenUSD camera uses the saved gravity, mat origin and aim to reconstruct the mount. The horizontal aperture and focal length give the centered render projection using the [Isaac Sim camera convention](https://docs.isaacsim.omniverse.nvidia.com/latest/ros2_tutorials/tutorial_series/tutorial_ros2_camera.html). Setup import reads the original camera settings and event timing. It ignores shot estimates and detected flight paths.

```sh
mkdir "$RUN/device"
"$b" generate-setup "$SHOTS" "$RUNS/dec29-04/folds.json" "$RUN/fit" \
  "$RUNS/lead-scenes-01" "$LEAD_PACKAGE" "$STRIKE_DIRECTORY" "$RUN/device/scenes"
"$b" capture-compact "$RUN/device/scenes" "$RUN/device/captures" 2
"$b" train-calibrated "$RUN" "$RUN/device" nominal "$RUN/device-freeze"
```

With a matching accepted [grid report](MAIN-GRID.md), replace `nominal` with its path and use a new output directory. The importer repeats the fit and acceptance check from the saved dots. It checks correction state, format and focal length. Use the same physical phone and focus conditions. Camera identity and focus equivalence cannot be inferred from those checks. Use the nominal run as a paired control. The grid term applies only to the saved mount.

The [sensor transform](../rust/lead/src/experiment/sensor.rs) maps centered luma, the address ball and training landmarks to the device principal point and focal scales after rendering. It applies the optional residual radial term once. Edges use border replication. Visibility from the original masks can only decrease. A separate training-only copy tests small radial changes (alternating ±0.01 in the normalized coefficient). This magnitude is an assumption. The geometry solver remains a pinhole approximation. Focus range, median exposure and assumed readout are recorded where available. Storm pixels stay instantaneous. Rolling trajectory labels use the readout estimate separately.

For the two-distance pilot, substitute the following commands for the device block. No grid or phone setup is required here. Both views of any one motion or source group must stay together. The second stand increases viewpoint diversity without supplying independent swings.

```sh
mkdir "$RUN/near"
"$b" generate-near "$SHOTS" "$RUNS/dec29-04/folds.json" "$RUN/fit" \
  "$RUNS/lead-scenes-01" "$LEAD_PACKAGE" "$RUN/near/scenes"
"$b" capture-compact "$RUN/near/scenes" "$RUN/near/captures" 2
"$b" train-calibrated "$RUN" "$RUN/near" nominal "$RUN/two-stands"
"$b" replay "$RUN/two-stands" "$FIELD" "$RUN/predictions-two.json"
"$b" score "$MATCHES" "$BASELINE" "$RUN/predictions-two.json" "$RUN/report-two.json"
```

`capture-compact` verifies byte-for-byte reconstruction before replacing each new pixel archive with lossless frame differences. The manifest still identifies the original pixels. The private training receipt records both collections, the original control on the same development views, the nine fusion candidates, and the selected model. Never use the historical real replay to select a candidate.

## First Main comparison

The historical replay and the research model both saw the same physical 1× take. This comparison changes processing and image resolution together. It cannot establish which lens is more accurate.

| Offline comparison | Earlier replay | Native research model |
|---|---:|---:|
| Ball flight readings | 19/32 | 25/32 |
| Joint passes, including misses | 9/32 | 10/32 |
| Speed MAE across each model's reads | 1.81 mph | 2.39 mph |
| Speed MAE on 18 shared reads | 1.83 mph | 1.67 mph |
| Elevation MAE on 18 shared reads | 0.62° | 0.60° |
| Direction MAE on 18 shared reads | 1.79° | 1.85° |
| Joint passes on 18 shared reads | 9/18 | 8/18 |

The native model added seven readings and lost one. Speed error averaged 4.23 mph on the seven added readings. Speed was low on 24 of 25 reads, with a mean signed error of −1.87 mph. Club speed MAE was 6.70 mph on 22 matched readings, with 24 estimates and 28 reference values in 32 attempts. Spin MAE was 1,312 rpm on 24 of 32 attempts. Keep these experimental weights out of the app.

The resting ball diameters inferred from the older mount geometry were 40.6–50.3 pixels. The first 184 eligible scenes projected 30.8–40.1 pixels. This observation motivated the separate near-mount experiment. Keep these 32 attempts as a diagnostic for that change. Use fresh sessions to assess any improvement.

## Evidence needed before deployment

The 32 December 20 shots share one mount and use reviewed ball locations and departure markers. Count no-reads in the denominator. A joint pass requires speed within 3 mph and elevation and direction each within 1.5° of TrackMan. Report paired errors as well as coverage. The 80 December 22 Ultra Wide shots stay in the historical benchmark.

Record a known calibration target across the center and edges in the same high-speed mode. Check scale, distortion, focus, exposure, correction state and row timing across independent remounts. Then collect new matched swings across clubs and speeds, keeping complete sessions separate for evaluation. Compare native and reduced images from the same frames with one algorithm to isolate resolution. Require repeatable speed, direction, elevation and coverage on the phone before changing production weights.
