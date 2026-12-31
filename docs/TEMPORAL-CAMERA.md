# Detecting a shot through temporary clubhead cover

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

Two paths use the same principle. First observe a stationary ball, then look for evidence of departure. In [Behind on iPhone](CONTINUOUS-CAPTURE.md), the native analysis refines timing for the recorded movie. In this separate offline experiment, a learned classifier watches a chronological RGB stream and invokes an optical clock after a candidate strike. The experimental forest has no connection to game scoring. It operates on a selected zone. It does not find that zone in a full phone image.

See [Dimple phone capture](DIMPLE-CAPTURE.md) for a separate native-resolution replay of the shared golfer on measured iPhone clocks. The original detector benchmark below is unchanged.

## What counts

The unit for splitting is a pair of successive attempts with the same rig and light. Each pair, all three camera views and its additional stress tests stay together. Train on 15 pairs per club, choose a threshold on two, and open the final three once. Across the 39 regulation club labels this gives 585, 78 and 117 pairs, so the blind portion is 15%. Each test club has a strike at ground level and one in each of 1–34, 35–68 and 69–102 mm, one practice pass and one whiff. Each integer clearance is represented somewhere in both training and testing. The longest tees are deliberate stress conditions. Measure the gap between surface and ball bottom.

The renderer produces 192 × 192 RGB images from Behind, Trail and Lead. Pose storage is indexed to avoid rendering identical holds over and over. Each camera stream includes empty ground, a descending ball, rest, a waggle, takeaway, the swinging club, a departure or a return, and another attempt. Each pass samples all 16 consecutive 240 Hz ticks from seven before the nominal frame through eight after, with fractional contact phases. Camera bumps and exposure changes are applied on replay. The original panel uses actual rendered club geometry. A separate paired challenge adds dark or bright moving patches around each event. The patch schedule uses the simulation clock during authoring only. Those overlays are controlled obstructions and are never presented as new people or new physical swings.

Limitations include a single tee-grass range environment with shared scenery within each club, a cropped club and ball, held setup poses, vertical placement without hands, an idealized approach and a visual floor on club penetration. This is a short repeated-attempt protocol, with an accelerated reset between attempts. It does not simulate a full golfer, varying grass lies, shaft bend, phone compression, calibrated rolling shutter, turf response, microphone waveform or hours of idle operation. No whole-body or launch-accuracy conclusion follows from this study.

## Detection and time estimation

Both arms see RGB pixels. The single-row baseline has reference tracking and adjacent-frame motion. The temporal arm also sees an ordered history over 17 sensor ticks. The inputs include color and contrast around the detected ball, motion on the rim, and changes across the wider crop. The fit uses simulated training observations only. The optional sensor noise floor is a feature augmentation to keep exact zeros in held frames from dominating the fit.

The six supervised states are setup or empty, stationary, address or obstruction, practice or whiff, strike confirmation, and early departure. They are phase labels. Address motion does not imply that every pixel of the ball is hidden. A notification fires at the first strike threshold crossing and suppresses repeats for 38 ticks. Development selection minimizes missed strikes plus three times unmatched alerts across both panels. No per-club calibration enters inference.

The post-trigger [clock](../rust/lead/src/venue/temporal/clock.rs) checks for a credible resting disk, outward observations and projected club approach. It can also accept calibrated PCM on a known camera clock with delay and propagation correction. The camera-only benchmark supplies no synthetic sound. One outgoing point requires corroboration. Conflicting or inadequate evidence produces a reason and no timestamp. The clock may look up to six frames beyond the trigger. Its uncertainty is a fit tolerance, with no calibrated probability attached.

Match the first alert between two frames before and 32 frames after an independently known event. For recorded development clips use the optical interval and camera timestamps. Count unmatched alerts, duplicates, misses and timing abstentions. Timing error is measured only on accepted contact estimates. The proportion within one frame divides by **all** intended strikes. At 240 Hz one frame is about 4.17 ms. False alerts per hour extrapolate from total monitored camera time and are sensitive to how frequently the simulated golfer swings. A zero count during a short test cannot validate a one-per-hour requirement. Per-view family intervals account for the paired events within a view. See [the field roster and benchmark](TEMPORAL-REAL.md) for the seven engineering targets and coverage rules. The detector does not estimate launch speed, angles or spin. Those targets need separately supplied readings and references.

## Reproduction

Use the [Rust stream decoder, timing model and scorer](../rust/lead/src/venue/temporal.rs). Synthetic tests use generated motion, occlusion and acoustic cues. They require no private recordings. The [original run card](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/cec19469e8f970729d14cfdd648ba89f1b41f364/docs/TEMPORAL-CAMERA.md#reproduction) preserves the dated renderer and capture environment. The replay uses saved video dictionaries and does not request renders.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib venue::temporal
```

For an existing private edition, set `EDITION` to the archive root. Keep the keys, recordings and hashes in place. Run the [combined split audit](MEASUREMENT-SPLITS.md) against earlier exposures and development recordings before fitting. The split checker cannot detect unlisted duplicates. Record the design, decisions, sources and limits in `protocol/RUN.md` using the [run card](../examples/measurement/RUN.md).

```sh
LEAD_TEMPORAL="$EDITION" LEAD_TEMPORAL_MODELS="$EDITION" LEAD_TEMPORAL_TRAIN="$EDITION" \
  cargo test --release --locked --manifest-path rust/lead/Cargo.toml \
  --lib venue::temporal -- --test-threads=1 --nocapture
```

The private checks verify the frozen manifest and recorded predictions, recompute scores, decode a pair of original and covered streams, compare measured features and timing, reconstruct training-state counts and recompute the full development threshold sweep. They do not rerun the renderer or retrain the complete forest.

The trainer uses fixed training inputs and development data to select a threshold. Freeze the code, models and thresholds before scoring. Keep chronological inputs, their keys and shot-level decisions separate. Only score after a complete prediction receipt exists. Retire the test after the first comparison. The [inference API](../rust/lead/src/venue/temporal/infer.rs) accepts the inputs for previously exposed phone clips separately from the [scorer](../rust/lead/src/venue/temporal.rs) and its sealed truth file. Real continuous field validation requires an independent attempt count.

For a frozen edition with completed returns and an unscored split, run the matching command below. The scorer verifies the frozen receipt, prediction hashes and references before creating the score directory. It refuses to replace an existing split.

```sh
cargo run --locked --manifest-path rust/lead/Cargo.toml -- temporal-score "$EDITION" dev
cargo run --locked --manifest-path rust/lead/Cargo.toml -- temporal-score "$EDITION" test
cargo run --locked --manifest-path rust/lead/Cargo.toml -- temporal-score "$EDITION" real \
  --truth "$EDITION/provenance/real/truth.json"
```

Private results are in `scores/{dev,test,real}`. Each summary includes coverage per camera, club, clearance band and camera-by-club pair. The baseline and temporal thresholds are stored in `models/thresholds.json`. The fitted arrays, camera inputs, optical references, links to private recordings and per-shot results stay outside Git.
