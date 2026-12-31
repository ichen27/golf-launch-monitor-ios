# Measuring launch from a single calibrated camera

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

See [training coverage](TRAINING-COVERAGE.md) for current split requirements. Published results and archives use their original generators.

**727 of 766 held-out regulation strikes passed (94.9%).** This is a synthetic benchmark with a calibrated camera and a known ball position. Real iPhone accuracy is unknown. The result covers launch speed and two angles. It does not establish carry, spin, distance or foam-ball accuracy.

## What counts as an accurate launch?

A regulation strike passes only when **all three** absolute errors are within the limits on the same shot. The speed limit is 3 mph. Elevation and horizontal direction each have a 1.5° limit. No-reads are failures. Speed and angle error summaries cover returned readings only. Whiffs test false launches separately. Foam strikes test whether at least four observations link into a track. Foam conversion, club delivery, spin and carry have no accuracy claim here.

## Results

The weights and solver were fixed at [0515974](https://github.com/ichen27/physics-informed-ml-golf-sim/commit/0515974) before scoring the reserved set. All three holdout runs use the same shots. The interval is a 95% Wilson interval over binary outcomes within this simulated shot mix. It cannot account for a gap between the simulator and real cameras.

| Evaluation | Passes | Rate | 95% interval | No-reads |
| --- | ---: | ---: | ---: | ---: |
| [Primary, up to 33 frames](../examples/trajectory/holdout.json) | 727 / 766 | 94.9% | 93.1–96.3% | 8 |
| [First 21 frames only](../examples/trajectory/short.json) | 690 / 766 | 90.1% | 87.8–92.0% | 8 |
| [Assumed focal length 1% high](../examples/trajectory/focal.json) | 711 / 766 | 92.8% | 90.8–94.4% | 8 |
| [Development, used to choose the method](../examples/trajectory/development.json) | 331 / 354 | 93.5% | — | 1 |

**Keep the extra 50 ms when available.** At 240 fps the extra 12 frames recovered 41 passes and lost four. In 664 of the 766 strikes, more footage was available. Indoor clips stop before the ball reaches the simulated net. The shared image bytes matched between the rendering runs. Shots with exposures above 1.35 ms passed 286 of 307 times, compared with 441 of 459 at shorter exposures.

**Errors concentrate at both ends of the speed range.** Of 39 failed strikes, 31 returned readings outside tolerance and eight had no estimate. The 758 readings had mean absolute errors of 0.58 mph, 0.22° elevation and 0.18° direction. Their 90th percentiles were 1.04 mph, 0.35° and 0.35°. The worst speed error was 34.44 mph. A reading can still be badly wrong even with a low average error.

| Reference speed (mph) | Passes | Rate |
| --- | ---: | ---: |
| Below 10 | 18 / 32 | 56.3% |
| 10 to below 30 | 122 / 126 | 96.8% |
| 30 to below 80 | 294 / 295 | 99.7% |
| 80 to below 150 | 277 / 286 | 96.9% |
| 150 or above | 16 / 27 | 59.3% |

The remaining 234 of the 1,000 held-out clips included 33 whiffs and 201 foam strikes. The estimator produced no false launches on those whiffs and linked a track on every foam strike. These controls are too few to establish a reliable real-world false alarm rate.

**What would establish 90% on a phone?** Freeze a candidate, record consecutive attempts with an independent monitor and use the [field protocol](FIELD-STUDY.md) to keep players and venues separate from development. Count untriggered swings, retain difficult shots and use the same three limits on each regulation strike. Report the shot mix, reference availability, false launches and uncertainty across sessions. Verify capture timing, orientation and camera calibration independently. The simulation starts with an impact-centered clip, accurate geometry and a familiar renderer. The 1% test perturbs only one camera parameter. Neither that test nor the Wilson interval covers mistakes in triggering, rolling shutter timing, pose, background or motion blur on a real phone.

## How the model works

1. **Search the frame.** [DenseBall](../vision/trajectory_net.py) is a 174,500-parameter convolutional network. It processes a 480 × 270 image and its difference from the first frame. An eight-pixel grid in the original image predicts ball likelihood, subpixel offsets and diameter. Nearby votes are combined at up to twelve peaks per frame.
2. **Refine the measurement.** [PrecisionNet](../vision/trajectory_precision.py) uses 305,798 parameters on paired 32 × 32 crops at the original resolution. It estimates center, apparent diameter and a separate error scale for each. The training loss includes a Laplace likelihood. These scales weight observations and do not tell the user the probability of an accurate launch.
3. **Recover motion.** The [tracker and solver](../vision/trajectory_fit.py) look for a resting ball near the calibrated origin and link detections moving away from it. A ball still present at the end can veto a launch. The fit uses each row's exposure time, apparent diameter, lens distortion, gravity and approximate lift and drag. It jointly estimates velocity, height and impact time. For low shots the fit also tests a ground phase with no bounce and a horizontal decay rate of 2.88 per second, approximating the simulator. It constrains initial vertical velocity to be nonnegative. These assumptions can fail on real turf. An apparent displacement caused by club occlusion can occur before impact. The solver allows a stationary segment before the fitted launch.

These models replace the proposal stage in the [scaling experiment](SCALING.md). The results above use the Python tracker and solver. [SwingScope on iOS](../iOS/README.md#automatic-trajectory-detection) can run both networks locally with its own tracker, geometry checks and foam projection. The Python benchmark does not measure iPhone accuracy.

To export the two checkpoints on macOS, follow the demo setup below and then run these commands from the repository root. The exporter checks the published checkpoint hashes and compares the Core ML outputs used by the app against PyTorch.

```sh
python -m pip install coremltools==9.0
python -m vision.ios_trajectory "$D" iOS/Fixtures
```

## Try one shot without any training data

Use Python 3.13 from the repository root. This downloads two state dictionaries and one synthetic burst from the [research release](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/tag/trajectory-v0.1.0).

```sh
python3.13 -m venv .venv
source .venv/bin/activate
python -m pip install -r requirements-vision.txt
D=private/trajectory-demo
mkdir -p "$D"
URL=https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/trajectory-v0.1.0
for f in dense-15.pt precision.pt burst.zip; do
  curl -fLsS "$URL/$f" -o "$D/$f"
done
grep -E ' (dense-15.pt|precision.pt|burst.zip)$' examples/trajectory/SHA256SUMS > "$D/demo.sha256"
(cd "$D" && shasum -a 256 -c demo.sha256 && unzip -qo burst.zip)
python -m vision.trajectory "$D/burst" "$D/dense-15.pt" --precision "$D/precision.pt"
```

Development shot 6400001 has a simulated reference of 110.65 mph, 3.40° elevation and 10.64° right. The burst contains only images and camera parameters. A successful run prints the launch and the linked track. A rejected shot returns a null launch.

For another burst, provide 10–48 sequential 960 × 540 PNG frames at 240 fps, with at least five resting frames, zero-padded filenames and a fixed camera. Supply `camera.json` in the example format. Eye and aim are in meters relative to the ground below the ball, with axes downrange, right and up. Focal length is in pixels, readout in seconds and k1 is the radial distortion coefficient in [Camera.project](../vision/scene.py). Rotation, digital stabilization, dropped frames or unknown calibration can invalidate the fit.

## Reproduce the experiment

All examples use the same [simulator](../vision/field_render.py) and [shot generator](../vision/shot_matrix.py). The 6,240 cropped training clips start at seed 6120000 and the 2,400 full-frame training clips at 6260000. The networks trained separately for 15 and 16 epochs on 61,265 and 80,103 paired patches. See [training curves](../examples/trajectory/training.json). The old scaling benchmarks now form one development set of 480 clips starting at 6400000. The held-out set starts at 6500000 and contains 1,000 different clips. These splits test new draws from a familiar distribution. The renderer supplies exact camera geometry. No player footage or measured launch monitor data entered training or evaluation.

Use the variables from the quickstart. The optional downloads are large. [Checksums](../examples/trajectory/SHA256SUMS) cover each release file. Unpack both holdout archives into the same directory. To run on an Apple GPU use `--device mps` in place of `--device cpu`.

```sh
for f in development.zip holdout-a.zip holdout-b.zip training.zip measurements.zip; do
  curl -fLsS "$URL/$f" -o "$D/$f"
done
cp examples/trajectory/SHA256SUMS "$D/"
(cd "$D" && shasum -a 256 -c SHA256SUMS && for f in *.zip; do unzip -qo "$f"; done)
python -m vision.trajectory_score "$D" holdout "$D/measurements/holdout" "$D/score.json"
python -m vision.trajectory_score "$D" holdout "$D/measurements/holdout" "$D/short.json" --frame-limit 21
python -m vision.trajectory_score "$D" holdout "$D/measurements/holdout" "$D/sensitivity.json" --focal-scale 1.01
```

To repeat pixel inference with the released weights, run the following commands with fresh output directories. The first stage reads only compressed images and their byte counts. The second uses these images and the proposed locations. The scorer joins simulator references after inference. The published measurements reuse the unchanged prefix of each video and process the extra frames against the same resting image. Floating-point results may differ with batch shape and hardware.

```sh
python -m vision.trajectory_detect "$D" holdout "$D/dense-15.pt" "$D/raw" --device cpu
python -m vision.trajectory_precision "$D" --split holdout --source "$D/raw" --output "$D/refined" --device cpu
python -m vision.trajectory_score "$D" holdout "$D/refined" "$D/recomputed.json"
```

The training archive holds the exact paired tensors in `patches/` and `detail/`. To train fresh weights without overwriting the downloaded ones, use a separate directory.

```sh
T=private/trajectory-training
mkdir -p "$T"
unzip -q "$D/training.zip" -d "$T"
python -m vision.trajectory_net "$T" --device cpu
python -m vision.trajectory_precision "$T" --device cpu
```

To render from scratch instead, use an empty directory and run `python -m vision.trajectory_data "$T" SPLIT` for `crop`, `training`, then `patches`, followed by `python -m vision.trajectory_detail "$T"`. For evaluation use `development` and `holdout` with `--extended`. Rendering requires a compatible OpenGL context.
