# Retargeting measured swing variation

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

[Motion profiles](../vision/omni_motion.py) let the [synthetic golfer](SWING-SCENES.md) follow timing and body changes derived from grouped inertial motion records. Use `quick`, `measured` or `extended` to vary how long the hands take to descend from their highest point. All three use measurements. Passing `None` preserves the previous rig. The change is visible in the windup and downswing. The last 45 ms of the approach, contact, ball flight and follow-through stay on the original trajectory.

## Run a comparison

Install the [vision dependencies](VISION.md) and prepare [Arc Lab](https://github.com/ichen27/arc-lab) with its Node dependencies installed. Set `ARC_LAB_ROOT` to that checkout. The following example generates the shared synthetic roster and compares the same training strikes with the original and equipped 7 irons. No private files, rendering or GPU are needed.

```sh
mkdir -p private
node vision/omni_events.mjs > private/motion-events.jsonl
python -m unittest discover -s tests -p test_omni_motion.py
python - <<'PY'
import os
from pathlib import Path
import numpy as np
from vision.engine_video import read_events
from vision.omni_equipment import equip
from vision.omni_motion import load_profiles, wrap_swing
from vision.omni_reference import _distribution, _measure_rig
from vision.omni_scenes import assignments, setup

events = read_events(Path("private/motion-events.jsonl"))
by_id = {e["id"]: e for e in events}
runs = {(club, name): [] for club in ("original", "equipped") for name in [None, *load_profiles()]}
reach = {k: [] for k in runs}
for row in assignments(events):
    if row["split"] != "train" or row["club"] != "7i" or row["control"]:
        continue
    base, _ = setup(by_id[row["event"]], row, Path(os.environ["ARC_LAB_ROOT"]))
    for club in ("original", "equipped"):
        if club == "equipped":
            equip(base, "7i")
        for name in [None, *load_profiles()]:
            swing = wrap_swing(base, name)
            runs[club, name].append(_measure_rig(swing))
            for t in np.linspace(-0.045, 0.05, 20):
                np.testing.assert_array_equal(swing.motion(t), base.motion(t))
            for t in np.linspace(-1, 0, 61):
                joints, _ = swing.body(t)
                for side in ("left", "right"):
                    span = joints[side + "Shoulder"] - joints[side + "Wrist"]
                    reach[club, name].append(np.linalg.norm(span) / (0.684 * swing.scale))
for key, records in runs.items():
    print(key, _distribution(records), "maximum reach ratio", max(reach[key]))
PY
```

For a preview, pass the returned swing to the existing `sample` function or `export_motion` along with the matching plan. Wrap each original swing once. A paired whiff should get the same profile as its strike. All derived poses must stay with their original family and split.

## Where the curves came from

[MultiSenseGolf v4](https://doi.org/10.7910/DVN/LCCLLW), published under [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/), supplied 200 selected indoor 7-iron swings across 23 golfer groups. See the [study methods](https://www.nature.com/articles/s41597-026-08648-4) for data collection. The recordings and per-person measurements stay private. This outcome-selected development sample cannot provide an independent accuracy test.

The [reference screen](../vision/omni_reference.py) uses actual sample times and the approximate impact annotation from the front camera. It discards tied timestamps and rejects gaps or implausible motion. Of 189 accepted attempts, four more fell outside a 200–650 ms hand-peak window and nine failed the stance check. We required a median horizontal foot separation of 15–70 cm and at most 20 cm excursion of the foot-to-foot vector from its median. These are practical screening choices. The remaining **176 attempts represent all 23 groups**.

For the second preceding impact, joint 0 represents the pelvis, 3 and 6 the feet, 12 a head proxy, and 16 and 20 the hands. The source uses centimetres with Y vertical. The median horizontal stance axis approximates the direction of play. The tilt and shift controls depend on this assumption. Only a right-handed output rig is supported.

Each source track is sampled at 17 instants. Eight intervals lead up to maximum hand height relative to the pelvis, and eight more lead down to annotated impact. The four channels are hand height relative to the pelvis, pelvis shift and rise relative to the foot midpoint, and head sway relative to the pelvis along the stance axis. The last three use changes from impact. Within each timing band we take a median per golfer, then the median across golfers. A golfer may contribute to multiple bands. At least five groups must support each band. Only these aggregate values, rounded to millimetres and milliseconds, ship with the rig.

| Profile | Peak before annotation | Attempts | Groups | Median lead |
| --- | --- | ---: | ---: | ---: |
| quick | 200 to under 300 ms | 54 | 10 | 277 ms |
| measured | 300 to under 400 ms | 75 | 15 | 345 ms |
| extended | 400 to 650 ms | 47 | 10 | 424 ms |

To verify against a private copy of the same development selection, install `h5py` alongside NumPy and set `IMC_MANIFEST` to its CSV. Use the fields `shot`, `golfer`, `club`, `imc_file` and `front_impact_unix_s`. HDF5 files must reside under the manifest directory. The dataset stream is `pns-joint-root-relative-position/cm-values` with `time_s` and a 63-column `data` matrix. This check reads only the inertial records and their alignment metadata.

```sh
python - <<'PY'
import os
from vision.omni_motion import derive_profiles, load_profiles
profiles, counts = derive_profiles(os.environ["IMC_MANIFEST"])
assert profiles == load_profiles()
print(counts)
PY
```

## What the rig reproduces

A continuous clock aligns the high point of the hand pair while preserving forward time. The club's own transition remains a distinct event. Shape-preserving interpolation drives bounded adjustments to pelvis position, torso tilt and grip height. The hand pair, hosel and clubhead translate together. The shoulders can glide by up to 5 cm, and the elbows are solved again against the anchored wrists. The previous random delay and grip drop are disabled when using these profiles. No individual golfer or measured club trajectory is reconstructed.

Each row summarizes the same ten training 7-iron strikes sampled at 240 Hz. The four motion columns report medians. Maximum reach divides shoulder-to-wrist distance by the rig's nominal two-segment arm length, 68.4 cm scaled by stature. It takes the maximum over both arms and 61 equally spaced instants in the second through contact. A ratio above 1 indicates that the procedural arm stretches to reach the grip.

The original setup uses the replay's grip location. The equipped setup used for the fidelity previews places the grip midpoint 10 cm below the butt on the modeled 92.63 cm socket-to-butt span. Each baseline keeps the earlier random transition delay and grip drop. Each profile replaces those controls.

| Club | Motion | Peak before impact (ms) | Peak above hips (cm) | Hand vertical range (cm) | Horizontal head span (cm) | Max reach ratio |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| Original | Baseline | 339.6 | 59.85 | 71.42 | 8.52 | 1.128 |
| Original | quick | 279.2 | 67.18 | 80.91 | 8.22 | 1.011 |
| Original | measured | 345.8 | 65.66 | 79.12 | 8.66 | 1.002 |
| Original | extended | 425.0 | 63.99 | 77.12 | 10.38 | 1.002 |
| Equipped | Baseline | 339.6 | 62.64 | 81.13 | 8.52 | 1.114 |
| Equipped | quick | 279.2 | 67.69 | 88.11 | 8.22 | 1.097 |
| Equipped | measured | 345.8 | 66.30 | 86.44 | 8.66 | 1.097 |
| Equipped | extended | 425.0 | 64.76 | 84.58 | 10.38 | 1.097 |

For each club setup, all 30 variations matched their own baseline motion arrays at 20 instants per swing from 45 ms before to 50 ms after contact. The equipped profiles still require up to **9.7% excess arm reach**. The solver prioritizes grip attachment and unchanged delivery, so these poses have a visible anatomical limitation. Wrist separation stays fixed at 8.2 cm. Timing within each band varies less than in the individual recordings. Transfer to different clubs, handedness and locations remains unverified. This check does not establish physical launch accuracy or better camera tracking.

## Optional arm reach fit

The preceding table describes the rig **before** reach fitting. With the equipped 7 iron, use `--fidelity --motion-profile measured --fit-reach` to enable the additional pass, or call `fit_reach(wrap_swing(base, name))` after `equip(base, "7i")`. Keep the same choice for a paired practice swing. The pass replaces the earlier shoulder glide. It leaves the pelvis, head, wrists, club and delivery fixed while adjusting chest, neck, shoulders and elbows, including during contact and follow-through.

Both wrist targets guide one rotation of the torso about the pelvis. A smooth ramp starts before the arm would straighten, so the solver can keep a small bend without an abrupt change of elbow direction. The pose limits are modeling choices. Added rotation is capped at 0.155 radians (8.9°) and each shoulder can slide toward its wrist by up to 4.5 cm scaled by stature. If this is insufficient the fit rejects the pose. No limb lengths are rescaled.

We checked the ten equipped training strikes at 60 Hz from 1.8 seconds before to 1.2 seconds after impact. Results are maxima over 181 poses per swing and both arms. The baseline fit is a numerical comparison available through the Python function. The scene option requires a motion profile.

| Motion | Reach before | Reach after | Added rotation | Shoulder glide | Chest shift |
| --- | ---: | ---: | ---: | ---: | ---: |
| Baseline | 1.114 | 0.996 | 6.52° | 26.1 mm | 57.3 mm |
| quick | 1.097 | 0.996 | 7.03° | 38.8 mm | 65.2 mm |
| measured | 1.097 | 0.996 | 6.67° | 34.1 mm | 61.1 mm |
| extended | 1.097 | 0.996 | 6.42° | 26.3 mm | 58.2 mm |

All 7,240 checked poses preserved both arm segment lengths, wrist targets, pelvis, head and club positions. The preceding hand and head measurements therefore still apply. The result enforces arm reach only. Shoulder loads, neck motion and joint comfort have no independent biomechanical validation.

Run the full roster check with the previously generated events and Arc Lab available.

```sh
OMNI_MOTION_EVENTS=private/motion-events.jsonl python -m unittest discover -s tests -p test_omni_motion.py
```
