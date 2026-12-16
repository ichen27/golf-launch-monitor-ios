# Portrait launch and contact solver

[PortraitSolver.swift](../iOS/App/PortraitSolver.swift) estimates one shot from the upright view beside the trail arm looking toward the target. It consumes the [portrait detector](PortraitDetector.md) output. The horizontal analyzer has its own calibration and models.

## What the app measures

Each input contains 16 consecutive grayscale frames at 240 fps. The frame size is 464 × 192 pixels within an upright 540 × 960 image. Supply the crop origin in the full image, the address and candidates in crop pixels, the camera position in meters, a world-to-camera rotation, focal length in pixels, and exposure and scan durations in seconds. The selected club supplies a nominal loft, length and mass from [the shot design](../vision/shot_matrix.py). A driver uses a 35 mm tee. Other supported shots use a ground-level ball.

1. The solver estimates the resting center from early detections near the address. It links outward detections using apparent diameter, confidence, travel, direction and velocity consistency. A persistent ball at rest in three of the final four frames vetoes a launch. The tracker scores each candidate by how closely its core brightness matches the resting ball, how uniform that core is and how it contrasts with a surrounding ring. This helps a short ball track win over a persistent club highlight. A valid path needs three detections, at least one ball diameter of travel and a start by frame 9, counting from zero.
2. A bounded robust fit estimates velocity and impact time from the observed centers and diameters. A point at horizontal position `u` in the upright image has a scan-time adjustment of `scan × (0.5 − u / 540)`. The fit uses gravity and a short-time drag approximation over the impact window. The Swift implementation solves four scaled normal equations with a trust region and a soft L1 objective based on [the original Python fit](../vision/dual_features.py). Outside the 48 ± 8 cm camera offset band, the v3 solver initializes with the full fit and then refines center motion alone. This limits bias from a blurred ball diameter and avoids starting the center-only optimization at an implausibly low depth velocity. It rejects a mean fit residual of 3 or more or an absolute fitted direction of 45° or more.
3. A four-frame background estimate isolates motion. In each of eight frames, the solver removes isolated noise and the stationary ball patch. It summarizes the largest remaining component near its lower edge. The 80 resulting features describe motion and brightness. A club reflection, body motion or poor lighting can still produce misleading features.
4. Ten frozen forests estimate launch and delivery. The first three consume the 19 geometry and setup features. The other seven also use the 80 silhouette features. Launch estimates blend with the geometric fit using weights selected on development data. Spin rate and the sine and cosine of spin axis come from separate regressors using estimated launch, delivery and strike. These are inferred contact and spin values. Optical rotation and flight projection are separate stages.

The returned vector contains ball speed (mph), launch angle (°), direction (°), club speed (mph), dynamic loft (°), path (°), face (°), attack (°), strike side (mm), strike height (mm), spin rate (rpm) and spin axis (°). Each track row contains frame index, x, y, diameter and confidence. An invalid burst or rejected track returns no reading. A missing or malformed model throws an error.

For a v3 camera outside the offset band, speed and elevation come directly from the perspective fit. Direction still uses the trained regressor. The solver approximates the club base as a point on the ground and shifts its horizontal position to the training viewpoint. A candidate needs four visible frames, a centroid within one ball diameter horizontally of address, a span of more than three diameters vertically and no excursion of ten or more diameters horizontally. If this fails, the zone model estimates delivery and impact from fitted launch and nominal club loft. Review flags this fallback. These rules cannot establish strike location or spin axis with certainty.

## Export and validation

Run from the repository root with the project's Python environment. Set `FROZEN` to the private directory containing `frozen.json`, `delivery.npz` and the matching detector checkpoints in `ball/`.

```sh
FROZEN=private/trail-arm/portrait/models
python -m vision.portrait_export "$FROZEN" private/trail-arm/app/PortraitSolver.bin
python -m unittest discover -s tests -p 'test_portrait_export.py' -v
```

The [exporter](../vision/portrait_export.py) checks the portrait station and hashes from the freeze manifest before packing the numeric trees. The `DTPS0001` format stores three launch blend weights, club profiles and 12 preorder forests in little-endian order. Splits use float32 features and float64 thresholds, as in [the trained Python models](../vision/dual_model.py). The launch-only spin control stays in Python for evaluation. Use the same detector checkpoints when exporting the Core ML assets. Keep all trained assets private.

The synthetic fixture tests require no private data. On macOS, one compiles the actual solver and checks a moving ball, equal-area motion components, a stationary ball and an incomplete window. See the [native replay instructions](../vision/portrait_native/README.md) to run the complete detector and solver on a split.

## Numerical agreement for the earlier v2 implementation

A development check on 550 synthetic trail-arm windows used the same decoded images, native detections and refined marks in Swift and Python. Both accepted 494 paths and rejected 56. Every track matched. With the final portrait v2 regressors, the largest difference was below 0.0014 mph for speed and 0.00006° for launch direction. Delivery and spin differed by less than 0.000001 in their respective units. Floating-point fitting can change which branch a decision tree takes near a threshold.

This check measures implementation agreement. It uses localized bursts, known simulated calibration and no shot labels. It cannot establish real camera accuracy, recovery of unrecorded shots, automatic impact detection or on-device latency.

## V3 training and comparison

Generate the [v2 inputs and baseline](PORTRAIT-TRAINING.md#reproduce-v2-with-authorized-inputs) first. Use the vision environment. The v3 recipe fits gradient-boosted trees on 4,938 training strikes, uses three-fold out-of-fold predictions for contact training and augments with 100,000 simulated training events. It perturbs club metadata on 20% of camera examples and half the launch-based delivery examples. This limits sensitivity to a stale selection. The player still needs to choose the club.

The following commands keep weights and answer keys private. Build the baseline runner from revision `f0c6d4f` in its own checkout and set `BASE` to the resulting executable. Use an unused output directory. Both models use the same detectors and still-air flight profile. Use the complete v3 app folder as `PORTRAIT_MODEL_DIR` when building iOS.

```sh
D=private/trail-arm
python -m vision.portrait_boost "$D/portrait" "$D/events" "$D/boost"
cp -R "$D/app" "$D/app-v3"
cp "$D/boost/PortraitSolver.bin" "$D/boost/PortraitZone.bin" "$D/app-v3/"
python -m vision.portrait_training render "$D/events" "$D/zone" --zone
bash vision/portrait_native/build.sh
for panel in fresh zone; do
  python -m vision.portrait_native.run "$D/$panel/inputs/test" "$D/app" "$D/$panel-before.jsonl" --binary "$BASE"
  python -m vision.portrait_native.run "$D/$panel/inputs/test" "$D/app-v3" "$D/$panel-after.jsonl"
  python -m vision.portrait_score "$D/$panel" "$D/$panel-score.json" "$D/$panel-after.jsonl" "$D/$panel-before.jsonl" "$D/app/Flight.json" --native-baseline
done
```

### Paired synthetic system results

Both panels use the same 1,000 test strikes and 100 whiffs. The standard station uses 48 cm lateral displacement before yaw. The second rendering translates the lens and aim together to a world lateral offset sampled uniformly from 16–27 cm per family, seed 39178291. These are two views of the same events. Changes affect tracking and inference. The v2 test families were excluded from training and used previously to evaluate v2. The new renderer and comparison reuse that lock. No recorded swings enter fitting.

A pass requires errors within 3 mph speed, 1.5° elevation and 1.5° direction together. A no-read fails. Mean absolute errors below use available readings. Direction has a known target line here. These impact windows exclude the live trigger and do not establish phone accuracy.

| Measurement | Standard v2 | Standard v3 | Closer v2 | Closer v3 |
| --- | ---: | ---: | ---: | ---: |
| Reads / 1,000 | 982 | 982 | 1,000 | 999 |
| Passes / 1,000 | 661 | 793 | 557 | 716 |
| False launches / 100 | 0 | 0 | 0 | 0 |
| Ball speed (mph) | 2.64 | 1.87 | 3.42 | 2.49 |
| Elevation (°) | 0.87 | 0.58 | 1.02 | 0.96 |
| Direction (°) | 0.32 | 0.20 | 0.66 | 0.12 |
| Club speed (mph) | 2.40 | 1.97 | 2.74 | 1.91 |
| Dynamic loft (°) | 1.23 | 1.01 | 1.33 | 1.12 |
| Path (°) | 1.37 | 1.17 | 4.02 | 1.71 |
| Face (°) | 0.62 | 0.50 | 0.76 | 0.55 |
| Attack (°) | 0.84 | 0.80 | 0.86 | 0.84 |
| Impact offset (mm) | 4.55 | 4.28 | 5.25 | 4.47 |
| Impact height (mm) | 3.90 | 3.72 | 3.97 | 3.77 |
| Spin (rpm) | 443.71 | 452.92 | 449.23 | 456.60 |
| Axis (°) | 3.65 | 3.38 | 10.01 | 4.67 |
| Carry (yd) | 8.87 | 7.85 | 9.62 | 8.84 |
| Signed landing side (yd) | 4.58 | 4.43 | 6.10 | 4.85 |

The standard station gained 181 passes and lost 49. The closer view gained 275 and lost 116. Paired 95% bootstrap intervals for pass-rate gains were 10.4–16.1 and 12.1–19.6 percentage points. Mean spin-rate error increased in both views. Independent phone recordings with synchronized reference data are still needed, especially for off-center contact, short chips, aim and capture coverage.

The separate [launch-v1](LAUNCH-BENCHMARK.md) development transfer control compares the bag-v2 and portrait detectors with a common Python tracker and fit. Core passes changed from 222 to 199 of 240 (no-reads 2 to 16), stress from 54 to 43 of 60 (0 to 8), foam from 8 to 12 of 60 (0 to 1), and false launches stayed at 0 of 40. These RGB panels lack the calibrated portrait inputs for the full system. Detector weights were unchanged between the two portrait builds. The launch-v1 test key was not used.
