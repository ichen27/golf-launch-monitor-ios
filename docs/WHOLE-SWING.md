# Comparing two Dimple camera setups

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

Use **Full swing** on Dimple's home screen. Pick **Side · Portrait** for a profile view from beside the trail arm looking toward the target or **Angled · Landscape** for the existing angled position. The game retains its landscape layout. The [capture guide](WHOLE-SWING-IOS.md) covers recording and review. The camera comparison uses manual clips with an approximate impact time. This paired study runs on a computer after export. The separate [portrait training and iPhone analysis](PORTRAIT-TRAINING.md) can analyze a take on the phone. Gameplay continues to use the installed release models.

## Reproduce the experiment

Use the [vision prerequisites](VISION.md) with Python 3.13, Node 24, ffmpeg and ffprobe. Use a fresh private directory. Generate both corpora and fit the two detector pairs with [the same starting checkpoints](DUAL-BALL.md). Run the [historical launch calibration](WHOLE-FLIGHT.md) for a local `private/flight-study/candidate.json`. For synthetic-only study of a stock flight profile, write an empty JSON object to that settings file and record this choice.

```sh
set -e
D=private/dual
P=private/pilot
DEVICE=cpu
fit_camera() {
  for split in train dev; do
    python -m vision.dual_features "$D/$1/inputs/$split" "$D/$1/features/$split" "$D/$1/models/ball" --device "$DEVICE"
  done
  python -m vision.dual_study "$D" fit "$1" "$P" private/flight-study/candidate.json
}
fit_camera portrait & p=$!
fit_camera horizontal & h=$!
wait "$p"
wait "$h"
for split in dev test; do
  python -m vision.dual_study "$D" run portrait "$split" --device "$DEVICE" & p=$!
  python -m vision.dual_study "$D" run horizontal "$split" --device "$DEVICE" & h=$!
  wait "$p"
  wait "$h"
  python -m vision.dual_study "$D" score "$split" "$P"
done
python -m unittest discover -s tests -p 'test_dual*.py'
```

Use `DEVICE=mps` for Apple GPU inference. Keep input files separate from the truth directories. Each event and its control belong to one split across both cameras. Check the pilot manifest, coverage and training hashes. Use a new directory when changing any component. Each fitted bundle contains two vision checkpoints, numeric forest arrays and a manifest with hashes, assumed flight settings and launch blending coefficients. Local model files and private footage stay out of Git.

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

```sh
head -n 1 private/pilot/train.jsonl > private/example.jsonl
python -m vision.whole_swing private/example.jsonl private/side --arc "$ARC_LAB_ROOT" --views hands --scan-ms 2.5
python -m vision.whole_swing private/example.jsonl private/control --arc "$ARC_LAB_ROOT" --views control --distance 1.86 --height .89 --tilt -16 --scan-ms 2.5
python -m unittest discover -s tests -p 'test_whole*.py'
```

At each position both native windows share an optical center, aim and focal length. The solver interpolates Arc Lab's grip and club motion onto the impact state. A procedural rig supplies segment geometry, joint locations, velocities and elbow and knee flexion. The model uses approximate articulated motion without measured body forces. Body geometry is sampled at frame center. The moving club and ball use exposure and sensor scan. The unmarked white ball is the default.

The outputs are 960-frame 1080p240 MP4s, camera metadata, projected landmarks and `motion.npz` under each event. [Pose checks](WHOLE-POSE.md) sample at 60 Hz. [Ball checks](WHOLE-BALL.md) use a fixed impact window. Projected joints being inside the image do not guarantee they are visible or detected. The three full-swing examples are training demonstrations. No full-body pose measurements enter the impact regressors.

## Fresh phone validation

[Calibrate each fixed station independently](WHOLE-CALIBRATION.md), then [replay an exported take](DUAL-CLIP.md). For a new session follow the [blind opportunity ledger and TrackMan scoring workflow](DUAL-SESSION.md). Keep all failed recordings. Real full-swing accuracy, automatic triggering and generalization to new phones and players remain unverified.
