# SwingScope launch benchmark v1

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

[Download the clips and calibration files](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/tag/launch-benchmark-v1) · [File hashes](../examples/benchmark/SHA256SUMS) · [Development results](../examples/benchmark/dev-scores.json) · [Held-out coverage](../examples/benchmark/test-lock.json)

Use these exact clips for every new post-shot launch comparison. A model sees a calibrated 240 fps burst from a single fixed camera. Its job is to return initial ball speed, elevation and signed horizontal direction, or abstain. A missed reading costs a strike. Giving a reading on a practice swing counts as a false launch.

## What the score means

The primary metric is the fraction of the **1,200 core regulation strikes** with all three absolute errors within **3 mph, 1.5° elevation and 1.5° direction** on the same strike, inclusive. Each clip counts once. Each of six groups has 100 indoor and 100 outdoor strikes. This makes a one-point gain worth 12 more successful launches. A 90% result requires at least 1,080 passes. The other three panels are mandatory and are never blended into this number.

| Panel | Development | Held out | Design |
| --- | ---: | ---: | --- |
| Core regulation | 240 | 1,200 | Driver, woods/hybrids, 2–5 irons, 6–9 irons, wedges, and a dedicated partial wedge group |
| Stress regulation | 60 | 300 | 50 each for high speed, putts, wide misses, high shots, low shots and unusual driver contact |
| Foam launch | 60 | 300 | 75 each at 4, 7, 9 and 13 g. Score the actual simulated foam launch before any conversion |
| Whiffs | 40 | 200 | Count any reported launch as false. The club passes a stationary regulation ball |
| Total | 400 | 2,000 | Independent scenes, evenly split between indoor nets and outdoor views within each panel |

This is a balanced skills test. There is no reliable estimate here of the frequencies of shots in real phone use. The first five core groups each devote seven of twenty slots to full swings, three to reduced swings, six to directional or shaped shots and four to off-center or poor contact. The partial group includes chips, pitches and bump-and-runs. Each group, environment and shot slot is assigned **before** simulation. A strike stays in its assigned panel even if it falls outside a model's limits. Stress includes deliberate extremes such as 225+ mph launches. Report separately how often the model abstains and how often it gives a bad reading. The shot mix and exact counts are in the [sampling plan](../vision/benchmark_plan.py) and the two coverage files. Speed histogram edges are 0, 15, 30, 60, 100, 130, 150, 205 and 240 mph, lower endpoint included.

### What varies

- The detailed renderer supplies JPEG frames at 960 × 540 with seven to eleven nominal pre-impact frames and at most 33 frames in total. Indoor windows stop before the 2.5 m net. Impact time is withheld. Short clips are retained.
- The main views span 50–105 cm in height, including a fixed 90 cm portion. Four out of five are within 15° of straight behind the ball. Others are 16–45° off-axis. One third of stress cases use lower positions and 46–64° views. Lens distortion, focal length, row timing, blur, JPEG quality, grain, ball color, light and mat vary.
- Outdoor exposure ranges from 0.15 to 1.1 ms. The 600 indoor core strikes split equally across 0.2–1.35 ms, 1.35–3.8 ms and 4.038 ms. White accounts for half of regulation clips. Orange accounts for half of foam clips. Foam uses a simplified drag and collision model, with the same assumed rebound coefficient for 7 and 9 g EVA.
- Every trial has a distinct render seed. Development draws from [8,000,000, 9,000,000) and test from [10,000,000, 11,000,000). Reserve both ranges from training. Prior trajectory and scaling holdouts remain useful regression cases. Keep them out of v1 scores.

### Fair comparisons

1. Use development to choose the architecture, training budget, thresholds and rejection rules. Keep the development set out of gradient updates. Record the commit, weights and hashes, training data, pretraining, compute, seed, hardware, preprocessing, fallback and latency before test scoring. Prefer repeated training seeds and publish their spread.
2. In a **detector comparison**, freeze calibration, tracking, solver, window, fallback policy and training data. Let each detector search all frames. For a crop refiner comparison, fix the proposal source and label the result as conditional on it. For a **system comparison**, allow the tracker and fit to change and disclose those differences. Keep device and desktop timing separate. Report median and p95 end-to-end time per clip, peak memory and any thermal slowdown alongside accuracy.
3. Isolate inference from answer files, renderer state and the test key. Allow only that clip's pixels and supplied settings. No fitting on other test clips, lookup by hash, test-time label inspection, or manual selection of good attempts. Freeze all candidate submissions for a round before releasing aggregate test results. The published clip hashes and private key separation support auditability. They cannot prevent intentional reverse engineering.
4. Compare models on paired clip IDs. Report gains, losses and a 95% paired interval against the preselected baseline. Report false launches, misses and tail errors even when the core rate improves. Treat a gain whose interval includes zero as inconclusive. Review regressions before adoption. The intervals describe shot variation within this simulation. They omit training variation and the gap to physical devices. After tuning on test feedback, new confirmatory claims need fresh reserved trials.

This benchmark starts with calibrated bursts. It cannot measure missed triggers, incorrect aim or height, dropped frames, real optics, foot or hand motion, spin, carry, foam conversion or generalization to real golfers. Indoor and outdoor share physics and rendering code with training. Whiffs cover one kind of negative only. Use the [field protocol](FIELD-STUDY.md) for consecutive real attempts with independent reference measurements.

## Reproduce the score

From the repository root with Python 3.13 and the standard development dependencies, replay the included development predictions without rendering or downloading videos.

```sh
python -m pip install -r requirements-dev.txt
B=examples/benchmark
python -m vision.benchmark_score dev "$B/dev-answers.json" "$B/dev-example.json" > /tmp/swingscope-dev.json
cmp /tmp/swingscope-dev.json "$B/dev-scores.json"
```

On development the two released CNNs passed 223/240 core, 54/60 stress and 8/60 foam strikes with zero false launches on 40 whiffs. The core result includes two no-reads and 15 inaccurate readings. The example uses the original regulation-only Python fit on every burst, including foam. The foam panel illustrates a mismatch in physics. It is unsuitable as a baseline for the app's foam-specific solver. No test predictions are bundled.

### Run inference

Install the [vision requirements](VISION.md) and the two [released checkpoints](TRAJECTORY.md#try-one-shot-without-any-training-data). Use a new directory for each split. These commands download about 1 GB of development clips.

```sh
python -m pip install -r requirements-vision.txt
D=private/launch-dev
mkdir -p "$D"
URL=https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/launch-benchmark-v1
for name in dev-inputs.json dev-1.zip; do curl -fLsS "$URL/$name" -o "$D/$name"; done
grep '  dev-' examples/benchmark/SHA256SUMS > "$D/checks"
(cd "$D" && shasum -a 256 -c checks && unzip -qo dev-1.zip)
M=private/trajectory-demo
python -m vision.benchmark_run "$D" dev "$M/dense-15.pt" "$M/precision.pt" private/dev-run.json
python -m vision.benchmark_score dev examples/benchmark/dev-answers.json private/dev-run.json --baseline examples/benchmark/dev-example.json
```

The reference run used `--device mps`. CPU is the default. Floating-point differences can change borderline decisions. For another model, use [inputs](../vision/benchmark_run.py) to verify the manifest and each clip. Read the compressed JPEG byte vector `images` and frame byte counts `sizes` with pickle disabled. Each file name is the first 24 hexadecimal characters of its SHA-256 digest. Calibration uses [Camera](../vision/scene.py) coordinates and seconds. The manifest includes tee height in meters, ball mass and diameter, exposure, rate and frame count. No launch numbers, visibility, club, shot type, impact offset, group or seed are supplied to inference.

Return a JSON object with `inputs_sha256` from the matching lock and `predictions` mapping every ID to `[mph, elevation_degrees, direction_degrees]` (right positive) or `null`. The [scorer](../vision/benchmark_score.py) rejects missing, extra, duplicate, nonfinite or malformed entries. MAE, 90th percentile and worst absolute error use readings only, in that order of units. Wilson intervals accompany rates. Paired intervals use 10,000 stratified bootstrap draws within shot group and environment with seed 2741. On controls the paired gain is the change in correct rejections.

### Artifact index and custody

| Artifact | Purpose |
| --- | --- |
| dev-1.zip and dev-inputs.json | 400 label-free development inputs and settings |
| test-1.zip through test-5.zip and test-inputs.json | 2,000 held-out inputs, 400 per archive. Extract all five into one separate test directory |
| [SHA256SUMS](../examples/benchmark/SHA256SUMS) | Release integrity for the two manifests and six archives |
| [Development lock](../examples/benchmark/dev-lock.json) and [test lock](../examples/benchmark/test-lock.json) | Version, aggregate composition and SHA-256 commitments for the inputs and scoring references |
| [Dev answers](../examples/benchmark/dev-answers.json), [predictions](../examples/benchmark/dev-example.json) and [scores](../examples/benchmark/dev-scores.json) | Complete worked scoring example, including missed readings |

Test answers and the sampling key stay with the evaluator. Submit frozen predictions for scoring with `python -m vision.benchmark_score test /path/to/test-answers.json candidate.json --baseline baseline.json` in the isolated scoring environment. Keep raw NPZs containing labels out of model inputs. Any change to cases, references or scoring rules requires a new version. The published archive bytes are authoritative.

To study generation locally, use a fresh private directory with the vision dependencies and a supported OpenGL context. Run `python -m vision.benchmark_render private/new-suite dev`, then `python -m vision.benchmark_pack private/new-suite dev`. For an independent test draw, supply a new random value in private/new-suite/key and repeat with test. New draws and platform-dependent rerenders are separate experiments. They cannot substitute for the v1 files.
