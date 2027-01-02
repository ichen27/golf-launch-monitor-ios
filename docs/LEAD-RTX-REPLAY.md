# Replay rendered Lead swings through Play

Use this opt-in simulator test to check ball placement, capture, launch and saved playback with [Lead horizontal 1×](LEAD-MAIN.md). Generate clips separately in Omniverse. Preserve the renderer, camera and scene revision, input hashes, source swing and model fingerprints with each batch. RTX describes the render step. The simulator runs the app on the Mac.

## What changed in Play

The automatic placement box spans 19–44% of the frame from the left and 38–76% from the top. The previous guide spanned 30–37% and 50–66%. That gives the ball center 8.48 times the previous area. The automatic search stays centered on the visible box even after calibration or a previous shot. A spare ball outside the box cannot outrank a ball inside. A second plausible ball inside still blocks automatic setup. The camera, timing, scale and [flight room checks](LEAD-MOUNTS.md) remain active. Only green means ready.

The detector retries the same silhouette checks at higher and intermediate brightness thresholds to handle grass and shade. It also retries a missed continuation during club cover with more closely spaced sample points. The minimum number of observations and the shape and motion checks are unchanged. The changes use the existing software and frozen models. They do not fit a new launch model to these swings.

### Matched comparison on 15 selected camera views

| Version | Ready | Triggered | Flights | Lost from previous release |
| --- | ---: | ---: | ---: | ---: |
| Original release | 3 | 3 | 3 | — |
| Wider search alone | 10 | 10 | 10 | 2 |
| Fixed search center, 22% width, brighter retry | 14 | 13 | 13 | 0 |
| 25% width and finer continuation search | 15 | 15 | 15 | 0 |
| Intermediate threshold for partial shade | 14 | 14 | 14 | 0 |
| Final scale check for nearby highlights | 15 | 15 | 15 | 0 |

There are only two source motions in this panel. All three common launches reuse the same swing. Their mean absolute ball speed error was 3.73 mph with both the original and final versions. Only one common shot has a comparable landing endpoint. Its two-dimensional first landing error was 16.12 yd in both versions. This supports a coverage improvement on this panel. It gives little evidence about a change in speed or landing accuracy.

### What happened on the other views

The third motion was held back until the first candidate covering 25% of the frame width was selected. It initially produced 6 saves and **3 flights in 11 views**. Inspection showed that in partial shade the lower threshold could join the ball to the turf while the upper one clipped its rim. The intermediate threshold recovered all four affected shots. It also exposed spare balls the previous thresholds had missed. After making changes against this panel, its final results are development results. It is no longer an independent test.

The first intermediate threshold also treated a ten-pixel feature near the lower edge of one bright scene as a second ball. The final check filters out a secondary candidate only when it is below the minimum usable diameter, less than 70% of the apparent size of the main ball and no more than three diameters higher in the frame. This last condition preserves small balls higher up the mat where perspective can shrink them. The rule is an approximation for one regulation ball on a mat.

A flight is a Play result that survived saving and reopening. No-reads remain in coverage. A case can be ready but receive a no-read if its measured motion does not support the requested estimate. The error table uses only reported values with valid reference labels and measures first landing in the horizontal plane, including the lateral component.

### Final replay results

One NVIDIA L40S rendered 42 complete clips, each with 37 distinct frames. The 38 swings below include deliberate framing and clutter stress cases. Four additional renders and four stationary repeats form the negative checks.

| Swing panel | Views | Ready | Triggered | Saved and reopened | Flights |
| --- | ---: | ---: | ---: | ---: | ---: |
| Matched comparison | 15 | 15 | 15 | 15 | 15 |
| Other angles, distances and backgrounds | 12 | 7 | 7 | 7 | 7 |
| Third motion after tuning | 11 | 7 | 7 | 7 | 6 |
| Total | 38 | 29 | 29 | 29 | 28 |

Six setups stopped at the one-ball check, two centers were outside the box and one view had insufficient flight room. The saved no-read was uncertain about speed. Of eight negative checks, the four stationary cases and both moving practice passes reached ready. The empty mat and two-ball scene did not. None triggered or saved a swing.

| Comparison with rendered reference | Samples | Mean absolute error |
| --- | ---: | ---: |
| Ball speed | 28 | 3.07 mph |
| Launch elevation / direction | 28 | 0.62° / 0.33° |
| Estimated spin / axis | 28 | 610 rpm / 1.74° |
| Carry / lateral landing | 24 | 11.70 yd / 4.02 yd |
| First landing in two dimensions | 24 | 12.31 yd |
| Club speed | 24 | 4.19 mph |
| Attack angle / club path | 24 | 1.61° / 3.30° |
| Face angle | 25 | 5.97° |
| Strike location in two dimensions | 25 | 18.65 mm |

The four background swaps contribute no landing errors. Speed had a signed bias of +3.07 mph. Spin was estimated on all 28 launches. The clubhead and shaft overlays each had fitted points in 26 of 29 saved shots. The optional 3D review reopened for all 29, with ball observations in 29 and head observations in only five. A visible overlay alone does not validate 3D club delivery or face contact.

## Inputs

To prepare the study scenes, run [prepare_rtx](../rust/lead/examples/prepare_rtx/main.rs) from the checkout root with an approved NativeSweep package, two source collections and a new output directory. Each collection needs `collection.json` and `scenes/`. Render the exported scenes separately. Keep `manifest.jsonl` for scoring after replay.

```sh
cargo run --locked --manifest-path rust/lead/Cargo.toml --example prepare_rtx -- \
  "$PACKAGE" "$TEMPLATES" "$MAIN_COLLECTION" "$OUT"
```

In the checkout containing the test source, put `cases.json` and clips in the ignored `private/lead-rtx/` directory. For example, one swing and its stationary control can share a file.

```json
[
  {"id":"p00","file":"p00.nv12","format":"nv12","pitch_deg":42,"roll_deg":3,"focal":1354.5454,"horizontal_fov_deg":70.6523},
  {"id":"p00-still","file":"p00.nv12","format":"nv12","pitch_deg":42,"roll_deg":3,"focal":1354.5454,"horizontal_fov_deg":70.6523,"stationary":true}
]
```

Each file holds 1–240 consecutive 1920 × 1080 frames at 240 Hz in tightly packed full-range NV12 or 8-bit `gray`. Gray supplies neutral chroma. Use the render camera's downward pitch, signed roll and focal length in native pixels, assuming square pixels and a centered principal point. The default setup uses a 7 iron, zero tee height and 0.55 ms exposure. Override with `club`, `tee_mm` and `exposure_s` when appropriate. Leave the first frame at address. Keep ball coordinates, camera height, impact tick and shot labels outside the request.

## Run

Prepare the [private field build](../iOS/README.md#enable-inference), including both model directory settings and the matching Unity simulator export. Set `DEVICE` to a dedicated iPhone simulator ID. Use the shared build queue on a shared host.

```sh
bash iOS/Tools/build-play.sh iphonesimulator test -project iOS/SwingScope.xcodeproj -scheme SwingScope \
  -configuration Debug -destination "platform=iOS Simulator,id=$DEVICE" \
  -jobs 2 -parallel-testing-enabled NO -test-timeouts-enabled NO ENABLE_TESTABILITY=YES \
  'SWIFT_ACTIVE_COMPILATION_CONDITIONS=DEBUG DIMPLE_LEAD_MOVIE' \
  -only-testing:SwingScopeTests/LeadMovieTests/testBoxRTX
```

Only a Debug simulator with this compilation flag includes the adapter. The test skips without `cases.json`. After a passing run, preserve the JSONL named by `private/lead-rtx/latest.txt` with the exact case list. Each row reports setup, arm, readiness, trigger, estimates, save and reopen separately. A missing launch or flight remains a case. Compare policies on identical clips, report coverage first and compare errors on common readings. Report stationary false triggers separately. Repeated views of a swing share one source.

The test repeats the first frame for calibration, then starts Shot Lab only when Play permits it. After a fresh lock it feeds frames in order with synthetic sensor timestamps, or holds the address frame for the stationary control. Each case uses a fresh simulator golfer and deletes its temporary library. The test exercises camera callbacks, the native tracker, analysis and stored replay. It does not measure live sensor noise, physical camera timing, real-time throughput or independent TrackMan accuracy. For original recordings use [continuous movie replay](LEAD-MOVIE.md).

## Score frozen reports

In a private reports directory, save each run as `<stem>.jsonl` and its case list as `<stem>-input.json`. Keep the companion list so [score_rtx](../rust/lead/examples/score_rtx/main.rs) counts missing results. Supply one `policy=stem` argument per batch. Use unique case IDs within each policy and identical IDs and inputs across policies.

```sh
cargo run --locked --manifest-path rust/lead/Cargo.toml --example score_rtx -- \
  "$OUT/manifest.jsonl" "$REPORTS" "$SUMMARY" stock=stock-01 wide=wide-01
```

`scored.jsonl` gives per-case errors. In `summary.json`, check `policies.<policy>.positive.all` and `negative.all` for stage counts, distinct source groups and per-metric samples. `paired.stock__wide.positive` reports gains, losses and changes in mean absolute error on shared readings. Positive changes mean more error. Carry is radial. First-landing error includes forward and signed rightward distance in yards. Indoor background swaps have no scored landing endpoints. These are comparisons to synthetic scene labels.

## Reproduce the box comparison

The comparison uses **three** unteed Pro 241 seven-iron swings, reusing each motion across camera views. The first 15 clips are `p00–p11`, `q02`, `s00` and `t00`. The first two fairway views share a ball position and differ in camera angle. The range has spare balls. Bay and Home reuse the Fairway motion as appearance checks and have no comparable landing endpoint. Each policy also gets three stationary controls made by repeating the first frame of `p00`, `p03` and `q02`.

1. Use the code at `f9e262a` as the control with only the simulator adapter and test added. For the widest experiment use 17.5–49% across, 37–81% down, preview seed (318.7, 318.1) and radius 190 in the private test build. The broad search retains the old recentering behavior.
2. Render the prepared USD through the [Kit render service](https://docs.omniverse.nvidia.com/services/latest/services/services_render.html). Use camera `/World/Lead`, 1920 × 1080, frame numbers 312 through 348 inclusive, 240 fps, path tracing at eight samples per pixel, denoising enabled and a single instantaneous camera sample per frame. This run used Isaac Sim 6.0.1 on one NVIDIA L40S. Use a new output directory each time. Exclude incomplete renders. Keep an ordered hash for each source image. The service on this host needed a workaround for a race when inspecting renamed temporary capture files. It restored only missing hidden scratch entries. No failed render requests or reconstructed frames entered the study.
3. Encode for transfer and decode to tightly packed NV12 at full size. Check the transfer digest, 37 distinct source frames, 37 distinct decoded frames and **115,084,800 bytes** per clip. These are compressed renders. Keep the same inputs for every policy.

```sh
ffmpeg -framerate 240 -start_number 312 -i rgb.%04d.png \
  -vf 'scale=out_color_matrix=bt709:out_range=full,format=yuv420p' \
  -color_range pc -colorspace bt709 -c:v libx264 -threads 3 -crf 14 -preset fast \
  -g 24 -frames:v 37 -movflags +faststart clip.mp4
ffmpeg -i clip.mp4 -vf 'scale=in_range=full:out_range=full,format=nv12' \
  -f rawvideo p00.nv12
```

4. Use the same source frame at address for the setup interval. Set `hold_tail` to 16 on each input. Continuing the final static view for 66.7 ms allows the 120 ms check for the original ball to return. The 37 actual frames end 100 ms after contact. The earlier cutoff stopped several decisions in progress. Keep the extension separate from the rendered frames and never count it as a fresh ball observation. Run the primary Play path and reopen the saved 1080p shot. Record any optional 3D review failure independently.
5. Reserve the other swing `r` until after choosing the search settings. Its positions are 00, 02–06 and 08–12. This is a stress check on one other motion from the training collection. It cannot establish performance on unseen golfers. Run additional range views `q00`, `q04`, `q05`, `q09`, bay `s02` and home `t05`. Preserve every failed stage and count stopped shots in coverage.

For extra negative controls use a stationary version of `r02` and four new USD overlays on `p01`. Keep the swing moving. Override `/World/ShotBall.xformOp:translate` with its fixed address location displaced by ±0.15 m on the USD Y axis for two separate passes. Hide the ball entirely for a third pass. For the fourth, leave it in motion and add a static reference to the ball 0.20 m to its left on X. Set `negative` to true and `truth_id` to `p01` in the report companion for these four cases. No negative contributes to accuracy metrics.

The simulated gravity, camera intrinsics and sensor timestamps are idealized. The renderer uses a global exposure. Play assumes 3 ms of row readout on the phone. That mismatch can bias the fitted launch. No timing correction was fitted to these swings. Repeating static frames, delivering bursts on a simulator and running on a Mac do not measure sustained phone throughput, dynamic exposure, rolling shutter, GPU load on the phone, or real-world false starts. The simulator lacked the optional system human-pose weights. Ball, clubhead overlay, archived 3D head points and full-body pose have different coverage. Keep scene sources, weights, recordings and row-level labels private.
