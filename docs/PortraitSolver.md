# Portrait launch and contact solver

[PortraitSolver.swift](../iOS/App/PortraitSolver.swift) estimates one shot from the upright view beside the trail arm looking toward the target. It consumes the [portrait detector](PortraitDetector.md) output. The horizontal analyzer has its own calibration and models.

## What the app measures

Each input contains 16 consecutive grayscale frames at 240 fps. The frame size is 464 × 192 pixels within an upright 540 × 960 image. Supply the crop origin in the full image, the address and candidates in crop pixels, the camera position in meters, a world-to-camera rotation, focal length in pixels, and exposure and scan durations in seconds. The selected club supplies a nominal loft, length and mass from [the shot design](../vision/shot_matrix.py). A driver uses a 35 mm tee. Other supported shots use a ground-level ball.

1. The solver estimates the resting center from early detections near the address. It links outward detections using apparent diameter, confidence, travel, direction and velocity consistency. A persistent ball at rest in three of the final four frames vetoes a launch. A valid path needs two detections and must begin by frame 9, counting from zero.
2. A bounded robust fit estimates velocity and impact time from the observed centers and diameters. A point at horizontal position `u` in the upright image has a scan-time adjustment of `scan × (0.5 − u / 540)`. The fit uses gravity and a short-time drag approximation over the impact window. The Swift implementation solves four scaled normal equations with a trust region and a soft L1 objective matching [the Python reference](../vision/dual_features.py).
3. A four-frame background estimate isolates motion. In each of eight frames, the solver removes isolated noise and the stationary ball patch. It summarizes the largest remaining component near its lower edge. The 80 resulting features describe motion and brightness. A club reflection, body motion or poor lighting can still produce misleading features.
4. Ten frozen forests estimate launch and delivery. The first three consume the 19 geometry and setup features. The other seven also use the 80 silhouette features. Launch estimates blend with the geometric fit using weights selected on development data. Spin rate and the sine and cosine of spin axis come from separate regressors using estimated launch, delivery and strike. These are inferred contact and spin values. Optical rotation and flight projection are separate stages.

The returned vector contains ball speed (mph), launch angle (°), direction (°), club speed (mph), dynamic loft (°), path (°), face (°), attack (°), strike side (mm), strike height (mm), spin rate (rpm) and spin axis (°). Each track row contains frame index, x, y, diameter and confidence. An invalid burst or rejected track returns no reading. A missing or malformed model throws an error.

## Export and validation

Run from the repository root with the project's Python environment. Set `FROZEN` to the private directory containing `frozen.json`, `delivery.npz` and the matching detector checkpoints in `ball/`.

```sh
FROZEN=private/trail-arm/portrait/models
python -m vision.portrait_export "$FROZEN" private/trail-arm/app/PortraitSolver.bin
python -m unittest discover -s tests -p 'test_portrait_export.py' -v
```

The [exporter](../vision/portrait_export.py) checks the portrait station and hashes from the freeze manifest before packing the numeric trees. The `DTPS0001` format stores three launch blend weights, club profiles and 12 preorder forests in little-endian order. Splits use float32 features and float64 thresholds, as in [the trained Python models](../vision/dual_model.py). The launch-only spin control stays in Python for evaluation. Use the same detector checkpoints when exporting the Core ML assets. Keep all trained assets private.

The synthetic fixture tests require no private data. On macOS, one compiles the actual solver and checks a moving ball, equal-area motion components, a stationary ball and an incomplete window. See the [native replay instructions](../vision/portrait_native/README.md) to run the complete detector and solver on a split.

## Numerical agreement

A development check on 550 synthetic trail-arm windows used the same decoded images, native detections and refined marks in Swift and Python. Both accepted 494 paths and rejected 56. Every track matched. With the final portrait v2 regressors, the largest difference was below 0.0014 mph for speed and 0.00006° for launch direction. Delivery and spin differed by less than 0.000001 in their respective units. Floating-point fitting can change which branch a decision tree takes near a threshold.

This check measures implementation agreement. It uses localized bursts, known simulated calibration and no shot labels. It cannot establish real camera accuracy, recovery of unrecorded shots, automatic impact detection or on-device latency.
