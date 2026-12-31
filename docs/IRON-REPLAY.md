# Seven-iron camera reconstruction

The [previous contact review](IRON-SPIN.md) suggested that measuring the strike location, club speed and loft more accurately might improve spin. This offline replay keeps the contact solver and its material parameters fixed. This experiment left scoring unchanged. See [seven-iron flight](IRON-FLIGHT.md) for the later device integration and its separate replay.

## Results on recorded swings

The original and revised camera inputs drove the same compliant strike model. All numbers below are paired mean absolute errors against the monitor. The counts include only valid references for that field.

| Field | Trail, 22 clips | Behind, 4 clips | All paired readings |
| --- | ---: | ---: | ---: |
| Heel/toe, mm | 2.95 → 2.97 (21) | 10.69 → 6.44 (4) | 4.19 → 3.52 (25) |
| Low/high, mm | 7.42 → 6.74 (21) | 7.32 → 7.54 (4) | 7.41 → 6.87 (25) |
| Dynamic loft, degrees | 1.76 → 1.48 (21) | 0.91 → 0.82 (4) | 1.62 → 1.37 (25) |
| Clubhead speed, mph | 4.57 → 2.76 (15) | 2.38 → 1.13 (3) | 4.21 → 2.49 (18) |
| Spin, rpm | 1,403 → 1,319 (22) | 995 → 923 (4) | 1,340 → 1,258 (26) |
| Spin axis, degrees | 6.87 → 6.69 (22) | 7.00 → 7.13 (4) | 6.89 → 6.76 (26) |

There were 54 seven irons across two visits. Twelve lacked a matched clip and 16 had a different club selected. Of the 26 usable offline delivery pairs, one had a prior pose fit but no valid raw phone launch. Including it accounts for the difference from an earlier 24-reference strike-height comparison. No real Lead setup qualified. The two visits differ in location, view, timing and shot mix. All returned quantities are inferred. These cameras did not directly observe the contact patch or ball rotation.

**Do not promote the follow-up.** The first reconstruction raised spin error to 1,350 rpm. The history-based follow-up was devised after seeing these results. It improved 15 of 26 shots and lowered median absolute error from 1,018 to 667 rpm, but the 95th percentile rose from 4,307 to 4,396 rpm. Joint passes within 300 rpm and 5° fell from five to two. Joint strike passes within 5 mm in both directions fell from seven to six. The descriptive paired interval on the 22 Trail shots spans a 40 rpm regression through a 206 rpm gain. It cannot estimate uncertainty across new sessions or golfers.

Four large heel-side misses contributed approximately half the remaining absolute spin error. Three of their measured coordinates fall outside the solver's supported face region. These attempts remain in the score. Confirm contact using registered face marks and collect new centered, heel, toe, high and low hits with synchronized phone and monitor readings before changing the model's operating limits.

## Methods

- **Input evidence.** The [pre-impact arc](IRON-SPEED.md) returned a speed cue on 20 of 22 Trail clips. [Moving iron edges](IRON-FACE.md) supported offsets on 15. Missing cues contribute no update. Each Behind recording used the [five-point club track](PORTRAIT-CLUB-DELIVERY.md) with the older locator and the synthetic delivery model. The underlying portrait baseline used a launch fallback. The Trail baseline used an archived offline image fit with previously studied screen alignment and scan timing. Neither represents an independent live trial.
- **First reconstruction.** Fit effective normal transfer, two nonnegative off-center loss coefficients, launch deflection and vertical gear response on 33 eligible historical seven irons. Choose shrinkage on 23 later historical deliveries. A bounded robust solve reconciles camera evidence, the initial delivery and the predicted ball launch. No spin enters this inverse step. The solver preserves face orientation, path and attack angle.
- **Exploratory follow-up.** Recheck the split inventory with the five earlier days as calibration. Of 85 records, 59 have the required contact and angle inputs. Estimate inverse smash, loft minus elevation and vertical strike via weighted medians from similar earlier swings. Missing speed and loft targets stay missing. Weight updates by local support and bound them. Use the image-only correction for heel/toe. The earlier-day data are disjoint from both replay days. Prior inspection of these visits limits all results to development.
- **Scoring.** Recompute each spin with the identical seven-iron solver and frozen profile. Swap speed, loft or strike separately to diagnose sensitivities. Their individual effects need not add up. The standard measurement report scores each view independently with signed bias, MAE, 95th percentile, no-reads and joint success. The paired resampling interval is descriptive. No replay label is used to fit a parameter or choose a result per shot.

## Run

Use stable Rust for reconstruction, calibration and scoring, and Node 22 or newer for impact. The synthetic tests need no private data.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib venue::iron
cargo test --locked --manifest-path rust/ios-tools/Cargo.toml -- iron::tests
node --test tests/iron_replay.test.mjs
```

For a private study use a new directory and the [recording inventory](MEASUREMENT-SPLITS.md). Prepare these JSON arrays outside Git.

| File | Row contents |
| --- | --- |
| train.json, dev.json | Disjoint earlier days. Unique string id, ISO day, delivery as in [the impact study](IRON-SPIN.md), and launch containing speed in mph, loft in degrees of elevation, and direction in degrees. Strip spin and references. |
| blind.json | Same fields with a later day and a camera delivery, plus view (trail or behind). Use launch from the same calibration as the pose. Optional Behind trace contains club speed, dynamic loft, path, face, attack, side and height in order. |
| motion.json, face.json | One result per Trail id from the two extraction steps above. Add the id to each result. Use null clubSpeed or null side and height when missing. |
| labels.json | Evaluator only. One id and view per replay attempt, measured delivery, total spin in rpm and signed axis in degrees. Use nulls for unavailable fields. |
| guarded.json | The previously frozen contact options object. Keep it unchanged throughout. |

Check each combined inventory before its fit. For the follow-up change all earlier historical days to training in historical.jsonl. Keep both recorded visits in development. No new detector training is performed. Maintain all no-reads, original inputs, fitted files and the key as separate private artifacts.

```sh
R=private/iron
M=rust/lead/Cargo.toml
cargo run --locked --manifest-path "$M" -- measurement-splits "$R/inventory.jsonl" --holdout-session
cargo run --locked --manifest-path "$M" -- iron-reconstruction "$R" "$R/frozen.json"
node vision/iron_replay.mjs "$R" "$R/outputs.json"
cargo run --locked --manifest-path "$M" -- measurement-splits "$R/historical.jsonl" --holdout-session
mkdir "$R/second"
cp "$R/blind.json" "$R/guarded.json" "$R/second/"
cargo run --locked --manifest-path "$M" -- iron-history "$R" "$R/second/frozen.json"
node vision/iron_replay.mjs "$R/second" "$R/second/outputs.json"
for folder in "$R" "$R/second"; do
  cargo run --locked --manifest-path rust/ios-tools/Cargo.toml -- iron-replay-score "$R/labels.json" "$folder/outputs.json" "$folder/comparison.json"
done
```

The full follow-up uses the combined output in the second folder. Its optics_only and launch_only rows retain the first experiment's controls. The scoring adapter intentionally omits launch scoring because ball launch is an input here. Keep all subject-level results private.
