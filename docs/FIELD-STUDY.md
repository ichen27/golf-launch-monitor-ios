# Testing the camera and flight models

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

See [training coverage](TRAINING-COVERAGE.md) for current split requirements. Published results and archives use their original generators.

**Status** · Development experiments. Independent iPhone accuracy remains unknown. These archived comparisons use the original detector and foam conversion weights. For current practice scoring, see [club-based scoring](FOAM-PHYSICS.md#club-based-scoring).

## Capture a calibration clip

Use a fixed landscape phone, the rear wide lens and the same video format as the swings. In the manual recorder, film a rigid vertical boundary with black on the left and white on the right against a uniform background. Slide it horizontally across the central half of the frame in both directions, several times. Keep the edge parallel and avoid rotations. Aim for at least eight frames per direction moving three or more pixels per frame. Record under bright light. Export the original movie.

Install Rust and FFmpeg with `ffprobe` on your path. Run from the repository root.

```sh
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- field-camera private/edge.mov
```

The fit compares edge slant with horizontal speed. It subtracts constant tilt, rejects weak sweeps and reports signed full-frame row readout in milliseconds. The estimate assumes continuous frames and a single straight edge spanning the central 70% of the height. Repeat in both directions with a second recording. If the estimates disagree or the clip has dropped frames, leave correction off. In **Lens / tee → Sensor timing**, enter the repeatable signed value rounded to 0.05 ms. This setting is saved locally for that camera name, format and frame rate. Zero disables it. Recheck after device changes.

The exposure warning above 1.35 ms marks a training coverage concern. It is independent of row readout. The saved exposure is a snapshot, not a measurement for every frame. The edge method passed synthetic tests for both scan directions. Physical calibration is still required.

## Collect independent references

1. Freeze the build, settings and ball configuration. Keep an independent attempt log using [attempts.csv](../examples/validation/attempts.csv). Start a row before each strike or control. Count even swings that produce no clip. Include false triggers as controls. Keep new recordings separate from historical diagnostics.
2. Record regulation shots simultaneously with an independent launch monitor. Use raw launch readings and unique reference IDs. Include wedges, partial swings, irons and high-speed drives in indoor and outdoor sessions. Keep every player and venue in exactly one split. Use stable pseudonyms. Never infer pairings from shot order or club labels.
3. Weigh each foam model, measure its diameter and document rebound at relevant speeds. Record the incoming and outgoing normal speed against a fixed surface under repeatable conditions. A drop test alone does not establish behavior at club speeds. Use a repeatable rig or independent delivery measurements to match foam strikes to separate regulation strikes. Mark unmatched shots explicitly by leaving matched fields blank.
4. Measure first landing independently on level ground in calm conditions. For roll, record horizontal distance from origin to rest minus distance from origin to first contact, in yards. Use only comparable ground, slope, wind and surface conditions. Keep normalized monitor distances and virtual game results out of the reference columns.
5. Export each recording to its own folder under a dedicated private directory. Include exactly one shot.json per capture. Keep personal video, reference logs, identity keys and calibration files outside Git.

| Roster fields | Values |
|---|---|
| attempt, split, player, venue | Unique attempt ID, development or holdout, player code, venue code |
| environment, ball, outcome | indoor or outdoor, foam or regulation, strike or control |
| capture, monitor | Exact shot.json id and independent monitor ID. Leave capture empty if no trigger |
| mph, elevation, direction | Raw readings on the struck ball in mph and degrees, positive right |
| measured_rpm | Independently measured spin only. Leave absent or estimated spin blank |
| landing_yd, matched_delivery | Actual regulation carry. For foam, supply a unique matched regulation delivery ID or leave both blank |
| surface, roll_yd | Optional green, fairway, rough, bunker or tee and signed regulation rollout |

```sh
mkdir -p private/field/records
cp examples/validation/attempts.csv private/field/attempts.csv
# Fill the private roster and add exported shot folders before scoring.
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- field-benchmark private/field/attempts.csv private/field/records private/field/report.json
```

The [scorer](../rust/lead/src/spin_evidence/simulation/images/field/benchmark.rs) counts valid launch reads over all strikes, including untriggered shots. Controls have separate false capture and false launch counts. Errors use available pairs only and report sample size, signed bias, mean absolute error, 90th percentile and worst absolute error. Missing evidence stays null. Estimated spin is excluded from optical performance. Roll is compared only on matching surfaces. The scorer checks IDs, ball mode and split leakage. Independent measurements, frozen builds, complete logs and delivery matches require human verification.

Proposed targets are 98% read coverage, mean absolute errors of 2 mph speed, 1° elevation, 1° direction, 300 rpm accepted optical spin, 5 yd regulation carry and 10 yd matched foam transfer. A mean inside a target is insufficient when coverage is poor. Inspect sample sizes and the tails. Collection goals are 500 empty backgrounds, 2,000 labeled real swing clips and 1,000 paired phone and monitor attempts. The paired set can overlap the labeled set. None are claimed here.

## Reproduce the synthetic experiments

Use stable Rust and the [LibTorch setup](../rust/vision/README.md). The renderer uses macOS CGL. Timing tests require FFmpeg with libx264. These checks exercise the published controls without fitting a new app model.

```sh
cargo run --release --locked --manifest-path rust/lead/Cargo.toml --bin lead -- field-physics
cargo test --release --locked --manifest-path rust/lead/Cargo.toml --lib -- spin_evidence::simulation::physics::
cargo test --release --locked --manifest-path rust/vision/Cargo.toml --lib -- ball::training::tests:: ball::score::tests:: ball::timing::tests::
```

The original trainers remain retired. To repeat the full offline study with the [BallNet release](BALLNET.md), use the Rust library calls below. Keep the prior weights, candidate weights, clip folders and caches private. Start with a fresh directory and at least 25 GiB free.

1. Call [`lead::spin_evidence::simulation::images::field::reproduce_archived`](../rust/lead/src/spin_evidence/simulation/images/field.rs) with `(root, "train", 100000, false, None, 2)` and `(root, "test", 928, true, None, 2)`. To add consented stills of empty rooms, pass `Some(plates)` in a separate new training directory of 1,000 clips. Use 16:9 landscape JPEGs with a lowercase `.jpg` suffix. Camera pose, shadows and background depth are approximate. Keep training backgrounds out of evaluation.
2. For each training count of 100,000 and 10,000, create [`dimple_vision::ball::training::Schedule::Field(count)`](../rust/vision/src/ball/training.rs). Call `collect(root, cache, 2, false)` and `reproduce_archived(cache, prior, output, device, 3)`. Give each count a distinct cache and output path. Use the original `shots.pt` as the prior for both fits.
3. For the original weights and each candidate, call [`dimple_vision::ball::score::Study::exposure`](../rust/vision/src/ball/score.rs) with `(root, 928)`. Compare exposure groups with [`dimple_vision::ball::timing::score`](../rust/vision/src/ball/timing.rs) on the test folder, first with `h264` false and then true.
4. To repeat the separate 500,000-pair comparison with the original default flight coefficients, use [`dimple_vision::foam::reproduce_archived`](../rust/vision/src/foam.rs) with `(true, Some(500000), lead::launch::INITIAL)`.

The [renderer](../rust/lead/src/spin_evidence/simulation/images/field.rs) uses a fixed 224 × 144 impact crop on a 960 × 540 virtual sensor for training and full frames for evaluation. Each archive contains compressed JPEG frames, frame sizes, metadata and separate ground truth. The fixed training crop retains scale and may lose the ball as it leaves. Exposure spans 0.15–4.15 ms indoors with a 4.038 ms stress condition, versus 0.15–1.1 ms outdoors. Row readout varies from 0.3 to 4.15 ms. The generator samples the [shot library](SHOTS.md) with fresh seeds. The 240 clips reuse the simulator and are a development comparison. They cannot validate a physical phone.

The [training pass](../rust/vision/src/ball/training.rs) samples at most one visible post-impact-time patch and one negative per clip. Whiffs can include a resting ball. Each candidate fine-tunes the published weights for three epochs. Full-frame evaluation counts missing reads as failures. The [timing comparison](../rust/vision/src/ball/timing.rs) repeats the launch fit with row correction disabled on identical detections. An additional H.264 encode/decode approximates the phone's bit budget per pixel. It starts from JPEG frames, so it cannot duplicate the native camera pipeline.

## Flight and impact

The archived app read one bounded five-term profile from its local primary foam bundle and used the standard defaults when the file was absent. The extended network changed the launch estimate only. Captures sent the same coefficients to the offline course and range. Presets, standalone games and the Unity player kept their existing tuning. Exported game strokes omitted flight coefficients. Model inputs outside the historical calibration range remain uncertain.

The [physics study](../rust/lead/src/spin_evidence/simulation/physics.rs) reconstructs the KK ball drag and lift fits from figures 3b and 4b in [Lyu et al., 2018](https://doi.org/10.3390/proceedings2060238). It assumes kinematic viscosity 1.55 × 10⁻⁵ m²/s, blends overlapping drag regions and clamps the polynomial inputs. For 71.5 m/s, 6° and 3,000 rpm, carry is 266.7 m versus about 268 m in their figure 5 and 189.8 m for the defaults. This is a reconstruction of that paper's simulation. Its assumptions are unsuitable as universal game settings.

The optional rigid-head [impact solver](../rust/lead/src/portrait/views.rs) includes rotational inertia and contact offsets. The example uses illustrative head dimensions and inertia. A 20 mm offset reduces ball speed from 147.8 to 143.2 mph and reversing the offset reverses the vertical spin component. Conservation checks cover a free rigid head. They do not calibrate a real club, shaft, turf, deformation or ball. This solver is separate from the archived training recipe.

## Results and downloads

[Watch the exposure comparison](../examples/validation/exposure.mp4) at 4 frames per second or rebuild it on macOS with the [Rust comparison](../rust/lead/src/spin_evidence/simulation/images/field/demo.rs) by passing a private output directory to `lead::spin_evidence::simulation::images::field::demo::compare`. These are centered crops of one rendered shot at identical times. Brightness is held roughly constant to isolate blur.

![Simulated ball at 0.5 and 4.038 ms exposure](../examples/validation/exposure.png)

From 100,000 rendered bursts, 99,752 supplied at least one crop. The fine-tuning set contained 99,122 positives and 88,406 negatives. Each evaluation used the same 229 simulated strikes and 11 controls. The launch limits are 3 mph and 1.5° on both angles. The optical and aerodynamic experiments have separate scores.

| BallNet | Tracks / 229 | Regulation within limits / 174 | Above 1.35 ms / 69 | Shorter / 105 |
|---|---:|---:|---:|---:|
| Published shot detector | 186 | 101 | 22 | 79 |
| [10,000 clips](../examples/validation/field-10k.json) | 188 | 103 | 26 | 77 |
| [100,000 clips](../examples/validation/field.json) | 190 | 102 | 30 | 72 |

All three linked zero false tracks on the controls. Improvements on long exposures came with losses on short ones. Keep the published detector. These published comparisons used the historical Python tracker and excluded live trigger timing. The longer-exposure set has different lighting and shots, so differences between columns cannot be attributed solely to blur.

On the same regulation frames, the published detector and [correct row timing](../examples/validation/timing.json) produced 101 passes versus 68 without correction. With [additional H.264 compression](../examples/validation/h264.json), the counts were 90 and 60. The actual sensor readout is still unknown.

With plain foam, the [500,000-pair model](../examples/validation/foam-500k.json) returned 4,000 of 4,000 synthetic projections with 9.67 yd mean absolute carry error versus 9.79 yd for the [72,000-pair baseline](../examples/motion/foam-extended.json). Increasing rebound by 0.15 raised the new error to 17.47 yd among 3,999 returns. These tests use the original default flight terms for both networks. The modest gain does not validate a real foam ball. See the separate [driver and offset results](../examples/validation/physics.json).

The [field study archive](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/tag/field-study-v0.1.0) supplies the exact fine-tuning tensors (field-crops.zip) and separate full-frame evaluation set (field-test.zip). Check both against [SHA256SUMS](../examples/validation/SHA256SUMS) and unzip them under private/study to skip rendering. The trainer reuses complete cached batches. The larger training renders can be regenerated from the seeds. Candidate weights are experimental and excluded from the app. No personal images, calibration weights or field results are in the archive.
