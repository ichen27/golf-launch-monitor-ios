# Comparing two Dimple camera setups

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

Use **Full swing** on Dimple's home screen. Pick **Side · Portrait** for a profile view from beside the trail arm looking toward the target or **Angled · Landscape** for the existing angled position. The game retains its landscape layout. The [capture guide](WHOLE-SWING-IOS.md) covers recording and review. The camera comparison uses manual clips with an approximate impact time. This paired study runs on a computer after export. The separate [portrait training and iPhone analysis](PORTRAIT-TRAINING.md) can analyze a take on the phone. Gameplay continues to use the installed release models.

## Reproduce the historical comparisons

Use stable Rust and Node 24 from the repository root. The [paired camera library](../rust/lead/src/spin_evidence/dual.rs) preserves the retired study for offline regression. Its public tests use synthetic fixtures and require no detector weights.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib spin_evidence::dual::
```

For an authorized historical replay, keep the input windows and answer files in separate directories. Preserve the pilot manifest, event families, matched whiffs and original train, development and test splits across both positions.

1. Use `extract_folder` with the original detector for each position. Its callback receives batches of upright grayscale windows and returns per-frame detections in crop coordinates. Each detection is an array of center x, center y, apparent diameter and confidence. The [measurement code](../rust/lead/src/spin_evidence/dual/features.rs) fits launch with scan timing and extracts club silhouettes without consulting any answers.
2. For a frozen bundle, call `Model::load` with the original position. This checks the manifest and hashes of the two checkpoints and the forest archive. For reproducing the archived fit, `fit_archived` uses the verified training data and chooses launch blending weights on development data. It trains spin on out-of-fold delivery predictions. Supply the original [flight settings](WHOLE-FLIGHT.md). A stock profile uses an empty JSON object.
3. Use a fresh private directory for each comparison. Freeze both model bundles before any held-out predictions. Call `predict_folder` separately for each position, then `score` once with both sets of predictions. This checks pairing, includes missing reads, counts false launches on whiffs and writes the split report. Keep footage, fitted artifacts and per-shot results out of Git.

These historical half-resolution views differ from the newer 1× Main capture target. No camera or weight promotion follows from this replay.

### What is measured

- Each orientation receives 5,000 training strikes and 500 whiffs, 500 development strikes and 50 whiffs, then 500 held-out strikes and 50 whiffs. The same 13 clubs, intended shots, weather, light, exposure, phase, readout and hit IDs are used in both views. The orientations also differ in camera position, distance, angle, framing and scale. The comparison cannot isolate phone rotation. At most one sampled whiff is added per ten impacts.
- The impact renderer uses the engine trajectory, a rigid contact arc and simplified surroundings. A window covers 16 frames at 240 fps around an approximate impact, with up to one frame of phase jitter. Each window is a grayscale JPEG strip of half-resolution crops, 464 × 192 per frame. The simulator supplies setup geometry, a noisy ball mark and scan timing. These estimates are optimistic compared with physical captures.
- DenseBall and PrecisionNet are adapted per view. The tracker rejects a stationary ball and requires consistent outward motion. A perspective fit uses apparent diameter, raw timing, drag and gravity. A moving silhouette near the ground supplies club shape, spread and path cues. The fitted models estimate launch, speed, attack, path, dynamic loft, face angle and both strike offsets. The last two refer to center-face coordinates in mm. A club picker provides nominal equipment properties.
- Predicted delivery and launch on three held-out training folds feed independent spin-rate and signed-axis models. Axis uses sine and cosine. The control gets launch and selected club loft. The contact version adds predicted delivery and strike. No reference delivery or spin enters inference. The development set chooses how much to blend the raw geometry and fitted launch per axis.
- Each report includes missed attempts, false positives on whiffs, absolute errors on readings, common-shot errors and a paired 95% bootstrap interval for the change in launch pass rate. Passing requires speed within 3 mph, elevation and direction each within 1.5°. A missing read fails. The interval describes these simulated events, excluding training-seed and real-device variation. Timing is amortized desktop feature extraction per window in batches, excluding model load and flight.
- Default carry and lateral error use the shared still-air solver. The optional historical flight settings are scored separately. The simulator's wind and turf settings stay hidden. A fit to TrackMan can compensate for unmeasured conditions. Its coefficients are empirical, and the simulated launch-to-landing relationship differs from real shots.

## Paired synthetic results

Both models used the same starting weights and event IDs. The portrait camera looks along the target line from beside the trail arm. The horizontal camera stays 18° off the target line. Both sensors use equivalent timing with different scan axes in the displayed images. The 500 test strikes were excluded from fitting. The same event families had been examined from a different camera placement earlier, so this comparison is exploratory.

| Outcome | Side portrait | Angled landscape |
| --- | ---: | ---: |
| Reads out of 500 | 487 | 499 |
| All launch tolerances out of 500 | 332 | 331 |
| False launches out of 50 whiffs | 0 | 0 |

Portrait alone passed 86 and landscape alone passed 85. The difference was 0.2 percentage points with a paired 95% bootstrap interval from −5.0 to +5.2 points. The following mean absolute errors use only the 486 strikes where both pipelines returned a reading.

| Measurement | Side portrait | Angled landscape |
| --- | ---: | ---: |
| Ball speed, mph | 2.54 | 2.38 |
| Launch angle, degrees | 0.91 | 0.93 |
| Direction, degrees | 0.34 | 0.47 |
| Club speed, mph | 2.27 | 2.50 |
| Dynamic loft, degrees | 1.25 | 1.33 |
| Face, degrees | 0.66 | 0.81 |
| Path, degrees | 1.36 | 1.49 |
| Attack, degrees | 0.86 | 1.04 |
| Heel or toe, mm | 4.39 | 4.99 |
| Strike height, mm | 3.85 | 3.99 |
| Spin, rpm | 469 | 472 |
| Spin axis, degrees | 3.63 | 4.64 |
| Carry, yd | 8.09 | 7.74 |
| Lateral, yd | 4.50 | 4.77 |

Within each station's reads, including estimated delivery and impact reduced axis error from 7.94° to 3.63° for portrait and from 8.00° to 4.61° for horizontal. Spin rate changed from 493 to 470 rpm and from 488 to 472 rpm. The calibrated historical flight settings made carry error worse in both synthetic views. Keep the two flight estimates distinct. Both retrained detector pairs also regressed on the [broader RGB development comparison](DUAL-BALL.md). Keep the existing live scoring path until a separate physical recording session establishes transfer.

## Full-body demonstration

The separate 4 s generator uses a local [Arc Lab](https://github.com/ichen27/arc-lab) checkout with its dependencies installed. The study used revision `098ca372bdab1d559f6352da9c213ef721191bdd`. Set `ARC_LAB_ROOT` to that checkout. Use complete trajectories from the training split.

For the [original two views](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/176896f90815bb9222203a8adfaeb4d6b4e931ce/docs/WHOLE-SWING.md), read the first event from `private/pilot/train.jsonl`. On macOS with CGL and FFmpeg, pass that event and the Arc Lab directory to [`lead::venue::omni_render::whole::trial::trial`](../rust/lead/src/venue/omni_render/whole/trial.rs) twice. Start from `Settings::default()` with `readout = 0.0025` seconds. Use `&["hands"]` for the first output directory. Use `&["control"]` in a second directory with distance 1.86 m, height 0.89 m and tilt −16°. The full-body renderer remains an offline library.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib -- venue::omni_render::whole::
```

At each position both native windows share an optical center, aim and focal length. The solver interpolates Arc Lab's grip and club motion onto the impact state. A procedural rig supplies segment geometry, joint locations, velocities and elbow and knee flexion. The model uses approximate articulated motion without measured body forces. Body geometry is sampled at frame center. The moving club and ball use exposure and sensor scan. The unmarked white ball is the default.

The outputs are 960-frame 1080p240 MP4s, camera metadata, projected landmarks and `motion.npz` under each event. [Pose checks](WHOLE-POSE.md) sample at 60 Hz. [Ball checks](WHOLE-BALL.md) use a fixed impact window. Projected joints being inside the image do not guarantee they are visible or detected. The three full-swing examples are training demonstrations. No full-body pose measurements enter the impact regressors.

## Fresh phone validation

[Calibrate each fixed station independently](WHOLE-CALIBRATION.md), then [replay an exported take](DUAL-CLIP.md). For a new session follow the [blind opportunity ledger and TrackMan scoring workflow](DUAL-SESSION.md). Keep all failed recordings. Real full-swing accuracy, automatic triggering and generalization to new phones and players remain unverified.
