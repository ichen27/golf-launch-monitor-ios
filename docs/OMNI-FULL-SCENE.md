# Full-scene 3D camera evaluation

This offline study tests whether one fixed camera can recover scale from a ball on the mat, then observe the player, club and airborne ball from the same mount. Keep the [192 px impact study](RTX-REFIT.md) for trigger regression. This edition uses a different set of simulated swings. Neither study establishes field accuracy.

## What each attempt contains

The roster has 48 independent synthetic families, including 40 strikes spanning all 39 club selections and eight practice passes. Behind, Trail and Lead share motion, light, ball and time. The 40 development families comprise 33 strikes and seven controls. The eight reserved families comprise seven strikes and one control. No model fitting is part of the study. Do not count the 144 camera files as independent swings or tune on the reserved inputs.

| Movie frame, zero based | Content at 240 Hz |
| --- | --- |
| 0–299 | 1.25 s of a stationary white 42.67 mm ball on the mat. The golfer, club and tee are hidden. Each tick issues a fresh render with a small smooth change in fill light. |
| 300–539 | Hard cut to a separate second of swing motion, with the same camera. The shot may have a tee. |
| 540 | Simulated contact or closest-pass reference tick for a control |
| 541–576 | 36 post-contact samples through 150 ms. Check visibility before assuming the full interval is observable. |

Each upright Behind frame is 1080 × 1920. The two landscape frames are 1920 × 1080. All use the rear-camera [nominal focal length](OMNI-LENS.md) scaled into native pixels. Behind varies mount height and distance and keeps the reference ball in a fixed setup region. The wider Trail and Lead research positions let the whole body fit. In particular, Lead sits farther away with a shallower pitch than the close downward app setup. Use the positions independently for single-camera evaluation. Using the other views for triangulation would test a different system.

The [synthetic golfer](SWING-SCENES.md) follows procedural Arc Lab motion in a daylight range scene. Stature, tempo, clothing, lighting, camera and delivery vary. The rig checks mat clearance, testing low supports when a ground shot would penetrate the mat. A driver starts on a 35 mm tee. The answer key records each shot’s actual clearance, failed supports and any invalid motion seeds replaced before rendering. The calibration ball is always on the ground. The discontinuity at the cut rules out measuring continuous trigger behavior across the two segments.

## Build reproducibly

Use the repository Python 3.13 environment and Node, plus an [Arc Lab](https://github.com/ichen27/arc-lab) checkout with its dependencies installed. The first edition uses Arc Lab revision `d128cf57f7b26e5ba47178a47f69f01c1f43b1a2`. Use a fresh private destination outside the checkout. The generator rejects overwrites.

```sh
python -m vision.omni_eval "$ARC_LAB_ROOT" "$EDITION"
python -m unittest discover -s tests -p 'test_omni_eval*.py'
```

Set the environment variable `ARC_LAB_ROOT` and install OpenUSD Python bindings to exercise the optional rig and stage tests. A GPU is unnecessary for those tests.

On a private RTX host with Isaac Sim 6.0.1, FFmpeg with libx264 and a writable output directory, copy the synthetic packets and only these standalone Python modules from `vision/`.

```text
omni_eval_render.py  omni_stage.py   omni_render.py    omni_equipment.py
omni_golfer.py       omni_contact.py omni_exposure.py  omni_lie.py
```

Run a probe using the first development packet from the roster. Keep probe output separate. Check all three views before running the complete edition. Each job writes to new attempt folders. To resume, pass only the remaining packet paths.

```sh
/isaac-sim/python.sh omni_eval_render.py "$PROBES" "$FIRST_DEV_PACKET" --probe --spp 4
/isaac-sim/python.sh omni_eval_render.py "$RENDERS" "$PACKETS"/*.json.gz --spp 4
```

The renderer requests the same pose in every render product before moving to the next tick. It streams upright H.264 to FFmpeg. Use `--ffmpeg` for an explicit executable path. Each exposure uses one sharp midpoint with no integrated shutter, sensor readout, lens distortion, measured phone noise, frame drops or net collision. A fresh render is a new observation of the same setup. Temporal agreement alone cannot rule out a systematic height error.

## Check the data before scoring

For every attempt, place the three MP4s in the matching `inputs/<split>/<id>/` folder and place `capture.json` at `receipts/<id>.json` under the edition root. Verify transfer hashes before accepting any movie.

```sh
python -m vision.omni_eval_check "$EDITION/inputs/dev/$ID"
python -m vision.omni_eval_audit "$EDITION" --only "$ID"
python -m vision.omni_eval_audit "$EDITION"
python -m vision.measurement_splits "$EDITION/private/inventory.jsonl" --three-views --require-hashes
```

The public-input check verifies orientation, dimensions, packet timing, decode, blank frames, movement and duplicate statistics. The offline audit separately checks packet and label hashes, associates every tick with the expected reference, checks semantic registration and records both geometric and visible ball coverage. Its inventory groups the three views. The evaluation fraction uses all 48 independent families. The separate training-reserve check in the split utility requires a training cohort.

- Give the estimator only a single movie, its lens settings, a user zone, selected club and the gravity column of its orientation. The project’s Behind experiment uses no impact hint. The full rotation contains world heading, so explicitly disclose any use of it to supply aim.
- Keep `packets/`, `private/` and `receipts/` separate. They contain answers. Family keys include simulated delivery, launch, flight outcome and the ball center, cover orientation, face basis, shaft endpoints and joint centers at each motion tick. Coordinates are metres relative to the floor point below the ball. X is downrange, Y right, Z up. The render stage mirrors Y for USD. Pixel coordinates use the center of the top-left pixel as (0, 0).
- Each camera projection in the key includes a name list, 2D coordinates and geometric in-frame flags. The receipt reports actual visible pixel counts for ball, head, shaft and body on every swing frame. Individual joint projections have no occlusion guarantee. Ball-mask centroids can shift under partial cover.
- Freeze predictions and thresholds before joining the keys. Count every missed calibration, no-read, withheld launch, practice pass and frame exit. Evaluate calibration against both known height and a fixed-height baseline on the same attempts. Record use of a supplied tee height as a separate condition. Follow the [measurement standard](MEASUREMENT-STANDARD.md) for paired comparisons.

All movies, private packets, keys, inference assets and per-attempt diagnostics stay outside Git. The original impact study and iPhone app are unchanged.
