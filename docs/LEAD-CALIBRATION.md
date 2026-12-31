# Calibrating the Lead horizontal replay

> **Historical 0.5× study.** Use [Lead Main](LEAD-MAIN.md) for new captures, generation and fitting. Reproduce this study at [the archived revision](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/176896f90815bb9222203a8adfaeb4d6b4e931ce).

This study asks why every speed was high in the [four-model replay](LEAD-FOUR.md). It changes the measurement of the camera and ball while keeping the weights, solver, 80 clips and automatic image trigger fixed. This is an offline system comparison. The iPhone build and released models are unchanged.

## What changed

- **Distance to the ball.** The archived scale came from a thresholded silhouette and a recording-wide height estimate. An undersized ball in pixels places it too far away. The same movement in pixels then represents too many metres. The new measurement takes a temporal median of nine original luma crops and fits the outline to the projection of a sphere. For radius R, focal length f and projected minor diameter d, the optical depth is R × √(1 + (2f/d)²). The assumed ball diameter is 42.67 mm. The main calculation requires no tee height.
- **Orientation.** Two pairs of mat lines give the camera's forward and vertical axes. This assumes a flat, rectangular, target-aligned mat. Hand-placed search regions for these recordings seed the line finder. Each fit uses a frame 150 ms into the first clip of its recording. The implied focal lengths are within 0.6% of the archived value. Keep the recorded focal length and centered principal point. The mat normal and initial gravity disagree by about 4.1° for the longest recording and below 0.6° for the others. This does not identify which surface or sensor moved.
- **Motion blur.** Locate both ends of the moving ball's bright trail at three contrast levels and refine its center across the trail. Discard weak, inconsistent or partially overlapping measurements. Use the original track unless at least four refined points span 12 ms. All 80 qualify here. Use actual frame times. Exposure and sensor readout duration are absent from the archive. Keep the previous +3 ms row sweep as an assumption. A lower error after reversing the sweep would be insufficient evidence for its direction.
- **Optional reference calibration.** Within each training group take the median log ratio of reference to predicted speed and the median launch angle offsets. Bound the log scale to ±0.18, pitch to ±6° and yaw to ±8°. Apply these to camera depth and orientation and solve again. These adjustments absorb model, lens and timing errors too. They do not establish true camera pose.

## Matched results

Errors below are means of absolute differences from recorded TrackMan values. Bias is mean prediction minus reference. The speed tolerance is ±3 mph. Joint success also needs elevation and direction each within ±1.5°. All methods returned a launch on every listed attempt.

| Inputs or change | Attempts | Speed error mph | Bias mph | Elevation error | Direction error | Speed passes | Joint passes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Original image trigger and solve | 80 | 15.25 | +15.25 | 2.65° | 3.73° | 1 | 0 |
| Mat orientation alone | 80 | 15.29 | +15.29 | 1.04° | 0.86° | 1 | 0 |
| Resting sphere alone | 80 | 7.06 | +6.97 | 2.67° | 3.72° | 11 | 4 |
| Sphere and mat | 80 | 7.11 | +7.06 | 1.04° | 0.85° | 11 | 7 |
| Sphere, mat and blur | 80 | 5.45 | +5.41 | 1.11° | 0.82° | 21 | 7 |
| Above plus calibration in other time blocks | 80 | 2.29 | +0.72 | 0.85° | 0.64° | 59 | 54 |
| Original on later swings | 52 | 15.64 | +15.64 | 2.65° | 3.65° | 1 | 0 |
| Early calibration per recording, later swings only | 52 | 2.39 | +0.75 | 0.88° | 0.56° | 37 | 34 |

Distance explains the largest observed change. Replacing it alone improved every speed. Adding the mat primarily corrected direction. Refining blur reduced speed error further but slightly worsened elevation versus sphere and mat. The complete optical version improved 77 speeds and still read high on 79. Its 90th percentile absolute speed error was 10.64 mph.

**Test boundaries.** The three recordings contain 52, 14 and 14 swings from one known session. In the later-swing test, the first 18, 5 and 5 matched windows calibrate the three setups. Only the subsequent 34, 9 and 9 count toward the score. Their respective speed errors were 1.97, 3.59 and 2.76 mph. For the separate 80-shot comparison, each recording is divided into three contiguous time blocks. Fit on two and predict the omitted block, rotating until every swing is scored once. These folds can use later references for earlier swings. No prediction uses its own label. Five flagged launch references are retained. Removing flagged evaluation rows leaves 5.33 mph on 75 optical reads and 2.23 mph on 48 later reads with the same fits. One flagged label remains in early calibration.

**Exploratory transfer.** After reviewing those results, freeze just the first 18 pairs from recording A. Speed error on the other two recordings combined fell from 24.51 mph originally to 6.11 mph using optics and 3.20 mph with that calibration. Signed bias fell to −0.06 mph, with 16 of 28 within tolerance. The transferred adjustment slightly worsened direction versus the original (0.96° to 0.97°). On all 62 remaining shots including A, the corresponding speed errors were 17.01, 5.80 and 2.53 mph.

**Regression to address.** On the 26 common club-speed reads the optical version increased error from 4.21 to 5.00 mph. It supplied 31 matched reads among 53 labels. The time-block correction increased error from 4.34 to 7.96 mph on 25 shared reads. Optical spin-rate error fell from 2,265 to 2,139 rpm on 45 shared reads, while axis error increased from 24.39° to 24.66°. This is a statistical spin estimate. Keep the new camera path experimental until the club measurement can be validated separately.

**Scope.** The recordings already informed development. Known swing windows, supplied resting positions and a recording-wide estimate used to seed the tracker remain. This protocol tests retrospective agreement, with forward-only label access in one comparison. It cannot establish continuous capture accuracy, unseen-day performance or true sensor parameters. A fresh test should freeze the corrections, independently measure camera pose, ball scale and row timing, then collect a separate day with camera remounts, idle footage, waggles and misses.

## Reproduce with the private archive

From `rust/lead`, use Rust, locked dependencies and FFmpeg. The checksummed four-model run in `FOUR` contains `freeze/weights.json`, `predictions.json` and `report.json`. Set `FIELD` to the same archived windows and metadata, and `RUN` to a fresh private directory. The optical stage reads no TrackMan labels. Preserve its receipt before fitting corrections.

```sh
cargo test --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
cargo build --locked --release --examples
bin=target/release/examples
mkdir -p "$RUN/lines" "$RUN/diameter"
"$bin/observe" "$FIELD" "$FOUR" "$RUN/observations.json"
"$bin/diameter" "$FIELD" "$RUN/diameter/arc.json"
"$bin/lines" "$FIELD" --first > "$RUN/lines/first.json"
"$bin/calibrate" optical "$RUN" "$FOUR/freeze/weights.json" "$RUN/locked"
"$bin/calibrate" assisted "$RUN" "$FOUR/freeze/weights.json" "$RUN/locked" "$FIELD/Lead-05-recorded.csv"
"$bin/calibrate" transfer "$RUN" "$FOUR/freeze/weights.json" "$RUN/locked" "$FIELD/Lead-05-recorded.csv"
"$bin/compare" "$RUN/locked" "$FOUR/report.json" "$RUN/score"
```

The observation pass requires exact agreement with the saved tracks, trigger and geometry. The comparison pins this experiment's receipt hashes and verifies the original estimates before scoring. Different decoders or numerical results require a separately reviewed receipt. The JSON report retains all attempts and missing fields, paired errors, tails, flagged-row sensitivity, recording and selected-club groups. Selected club is archived metadata. The CSV has one row per prediction and empty fields for missing values. Keep all inputs, predictions, fits and shot-level reports private.
