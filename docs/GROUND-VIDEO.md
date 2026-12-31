# Pair a video observation with the measured ground

This offline experiment asks whether a measured camera pose helps recognize contact. It uses an independent hit or non-hit label. It has no effect on Dimple's capture, launch estimation, review or scoring. There are no fitted field weights or measured performance claims here.

The [Play calibration](../iOS/README.md#optional-3d-mat-scan) separately verifies an AR view against high-speed Main and can use that geometry for 3D review. The offline classifier still reads the original `groundScan` fields. Their presence does not indicate a verified transfer or a reconstructed swing.

## Inputs

Install stable Rust and FFmpeg with `ffprobe`. Keep camera files, manifests, labels, results and models private.

1. Prepare one JSONL roster per position, in attempt order. Use the original capture UUID for each saved clip. Keep an independent UUID and null features for every unfilmed attempt. The Behind [native feature extractor](../iOS/Tools/BehindVideoFeatures.swift) already emits `id` and eight fusion features. Give it the clip UUID in the camera manifest. Use its camera mode with a frozen crop head as described in [the Behind procedure](RTX-LIVE.md). An absent vector, including a Swift-omitted key, stays missing. Never write zeros for a missing vector.
2. List one sidecar path per line in `sidecars.txt`. Paths are absolute or relative to that list. Keep the original UUID directory names. Do not list a clip and a shot for the same ID. UUID matching ignores letter case. Duplicate IDs and conflicts in the video roster stop processing. Extra sidecars do not add attempts.
3. Fit only with a separate file of training labels covering the same IDs. Use `true` for a confirmed strike, `false` for a verified non-strike and `null` for unknown. The adapter accepts only the training split. Inference never opens labels.

Example video row with invented values

```json
{"id":"10000000-0000-4000-8000-000000000001","position":"behind","features":[0.8,0.4,0.3,0.9,0.7,0.1,0.8,0.9]}
```

Corresponding sidecar entry

```text
FullSwings/10000000-0000-4000-8000-000000000001/capture.json
```

Corresponding training label

```json
{"id":"10000000-0000-4000-8000-000000000001","split":"train","strike":true}
```

| Position | Accepted sources |
| --- | --- |
| `behind` | Original FullSwings `capture.json` with viewpoint `trailArm`. A linked `shot.json` can have placeholder gravity. |
| `trail` | Standard Trail `shot.json` or FullSwings `capture.json` with viewpoint `rear`. |
| `lead` | Lead `shot.json`, `Strike/<UUID>/capture.json`, or a FullSwings clip with viewpoint `lead` or impact position `Lead side`. |
| `close` | Close Trail `shot.json`, `Horizontal Close/<UUID>/capture.json`, or a FullSwings clip with impact position `Trail-side impact`. |

Only Behind can omit `position` in the video roster. To extract the eight local contrast and motion measurements from a 1920 × 1080, 240 fps landscape movie, run the following on a Mac with Xcode. Use `lead`, `trail` or `close`. This mode uses the unrotated sensor crop for each side view. It skips body poses and loads no model weights.

```sh
bash iOS/Tools/behind-video-features.sh private/features
private/features --side lead private/lead-inputs.json > private/lead-video.jsonl
```

Supply a JSON array of manifest objects like this one. The movie's parent directory must match its UUID. Give the unrotated ball anchor in 960 × 540 sensor pixels and the candidate event's asset presentation time in seconds. Derive both from the camera without looking at the outcome. Preserve failed candidates in the roster. The extractor rejects incomplete windows and invalid timing. Raw `frames.gray` archives need a separate frame reader or a precomputed vector.

```json
[{"id":"10000000-0000-4000-8000-000000000001","movie":"private/FullSwings/10000000-0000-4000-8000-000000000001/swing.mov","anchor":{"x":480,"y":270},"marker":1.25}]
```

Freeze the extractor, feature order and image window for each experiment. Use one vector per recording ID. Long recordings with several contacts require a separately audited event-to-window mapping before use.

## Run from the repository root

The synthetic tests create temporary examples, exercise both classes and verify that uncovered attempts survive prediction.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib venue::capture::
```

With private inputs available, audit coverage first. Use a fresh output path. Select `trail`, `lead` or `close` in place of `behind` for the corresponding experiment.

```sh
cargo run --locked --manifest-path rust/lead/Cargo.toml -- ground-video behind private/train-video.jsonl private/train-sidecars.txt
cargo run --locked --manifest-path rust/lead/Cargo.toml -- ground-video behind private/train-video.jsonl private/train-sidecars.txt \
  --train private/train-labels.jsonl --output private/ground-behind.json
cargo run --locked --manifest-path rust/lead/Cargo.toml -- ground-video behind private/dev-video.jsonl private/dev-sidecars.txt \
  --model private/ground-behind.json > private/dev-scores.jsonl
```

The audit counts every roster entry by status. Fitting reports total, fitted and unavailable rows, including missing labels. It needs at least one valid pair from each class. Prediction emits one UUID, status and raw sigmoid score per attempt. A null score leaves the existing video-only review available. Count that fallback separately. The output has no calibrated probability or operating threshold. Keep the experimental export separate from the bundled `BehindVideo.json`.

## What the model sees

The join checks the [version 1 scan](../iOS/Core/MatScan.swift) in `capture.groundScan` for clips and shots or top-level `groundScan` for a saved impact burst. Flat bursts use the folder UUID and their tilt and roll. FullSwings uses `upRaw` and shots use `calibration.up`. The adapter checks the independent camera kind and orientation, finite values, height limits, the original gravity and reported angles, and the capture gravity change. It rejects drift of 2° or more, disagreement with the stored drift, demos, interruptions and flagged mount changes. Data cannot rule out an unflagged sideways shift, yaw change or a scan of the floor under a raised mat.

The eight video values are followed by measured height in metres, downward tilt in degrees and roll in degrees. Each position gets its own L2 logistic fit. The training mean and standard deviation with a 0.05 floor define normalization. Inputs are clipped to three standard deviations. No IDs, labels, equipment, estimates, verdicts, tracking outcomes or reference measurements enter the feature vector. Neither `scanHasPair` nor the presence of a scan acts as a hit label.

## Field decision

- Before fitting, [check all source inventories together](MEASUREMENT-SPLITS.md), including pretraining. Keep each remount, day, session and physical attempt family in one split. Hold out complete unseen remounts and include independent participants and venues in the final field test.
- Collect strikes, whiffs, practice passes, pickups and empty intervals after each remount. Verify physical lens height and target with independent measurements. Log all attempts from a synchronized second view, including scan failures, missed captures, missing labels and camera switches.
- Compare a video-only fit with the augmented fit on identical training and evaluation pairs. Keep the frozen existing video model as a separate baseline. Freeze the feature extraction, tuning choices and threshold before opening the held-out labels.
- Report paired coverage and failures by position and remount. Include all-attempt hit recall, false alerts per monitored hour, unavailable outputs, fallback rates and variation across remounts. A gain confined to one mount or driven by more dropouts is insufficient evidence for deployment. Measure launch and flight accuracy separately under the [measurement standard](MEASUREMENT-STANDARD.md).
