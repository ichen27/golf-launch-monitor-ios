# Golf swing scenes for camera research

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

[The follow-up study](SCENE-FIDELITY.md) adds photographic lighting, 13 club profiles, grouped body motion, surface contact checks and a simulated phone clip.

[Watch the motion review](../examples/omniverse/scenes/scene-review.mp4) · [Download the animated course](../examples/omniverse/scenes/course-swing.usdc) · [Get six editable pose plans](../examples/omniverse/scenes/six-plans.zip)

![The range, simulator, fairway, rough, bunker and practice-swing examples](../examples/omniverse/scenes/six-scenes.jpg)

## What is ready

Six cases have animated OpenUSD stages and local Blender Cycles previews. The full course swing has a 240 Hz timeline, 60 Hz pose keys and additional keys at 240 Hz around impact. Open the self-contained USDC in a USD viewer, select `/World/Camera` and play frames 0–720. Contact is at 432. The inspection camera points slightly higher than the impact camera to include the top of the club arc.

The first segment of the movie slows 100 ms around contact by 10×. The pairs show selected instants from −25 to +37.5 ms, with a fixed crop at the lie below each view. The last pair illustrates two different shots. Each miss in the schedule also has its own matched strike. The golfer is procedural and right-handed. Body motion comes from [Arc Lab](https://github.com/ichen27/arc-lab), with a 7-iron timing experiment described below. The club profiles approximate equipment by type. The tee, ball and flag use the [scale conventions](GOLF-SCALE.md).

The previews use sharp 960 × 540 Cycles frames at 3–5 samples per pixel with denoising. The preview restores omitted primitive material bindings and dome illumination after USD import and adjusts display exposure by lighting preset. The film skips some instants and holds others for review. Camera calibration, row timing, color response, compression and motion blur have yet to be measured against an iPhone. See the [earlier RTX experiment](OMNIVERSE.md) for actual NVIDIA captures of three simpler club-only scenes. These six scenes have no RTX results yet.

## How much variety is there?

The [schedule](../examples/omniverse/scenes/schedule.jsonl) contains 216 generated strikes and 36 paired practice swings. The [planned inventory](../examples/omniverse/scenes/planned.jsonl) keeps both members of a pair in the same split. These files describe intended captures. Only the six examples below were previewed. No model was trained.

| Environment | Training | Development | Synthetic test | Possible surfaces |
| --- | ---: | ---: | ---: | --- |
| Driving range | 56 | 14 | 14 | Mat or tee grass |
| Indoor simulator | 56 | 14 | 14 | Mat |
| Course | 56 | 14 | 14 | Tee grass, fairway, rough or sand |

A geometry check at nominal impact kept the projected ball center, clubface origin and body landmarks inside the image for all 252 plans. In a −32 to +42 ms check sampled 181 times per control, the minimum distance between ball center and face origin was 139 mm. The ball stayed fixed for all 36 misses and moved by more than 25 mm by +38 ms for all 216 strikes. A distance between two landmarks alone does not prove clearance of every mesh point.

The design varies 13 club profiles, three finishes, four ball colors, five lighting conditions, golfer stature, clothing, complexion, tempo, framing, exposure and readout. Twelve shot presets include toe and heel contact, heavy shots, partial swings and chips. A control shifts the grip, hosel and clubhead together by 16 cm and holds the ball still. It has no delivery or launch answer. A control's shape names its parent preset.

The 29 grass divots and four sand sprays are visual effects. No soil calculation feeds the delivery or flight solver. A spray starts after nominal impact and cannot establish when the club first met the ground. Sand is concentrated among wedge shots. Before fitting a detector, counterbalance identical motions with and without debris, and include pre-existing divots, practice swings through grass and sand, thin strikes, topped shots, chunks and whiffs. Otherwise visible debris or venue alone could give away the label. The shared rig and scenery also make these synthetic splits easier than unseen people or courses.

## What the real swings changed

The development sample contains 200 paired swings from 23 participant groups in [MultiSenseGolf v4](https://doi.org/10.7910/DVN/LCCLLW). The [study methods](https://www.nature.com/articles/s41597-026-08648-4) describe an indoor 7-iron session with body sensors. Each pair provides one attempt. The front camera records at 30 fps and the head camera at about 20 fps. Use them to inspect movement and framing. Their timestamps and inferred body positions cannot resolve exact contact or supply a measured 3D clubhead path.

The sample was selected partly by outcomes and inspected during development. It is ineligible for independent evaluation. The audit discarded all 1,458 rows sharing timestamps in 90 records. It screened the second before the front camera's annotated impact, rejecting four gaps, two short windows, three implausible poses and two implausible movements. Passing a numerical screen does not establish visual quality. Of the 200 pairs, 144 still need visual review.

| Median per swing | Indoor reference, 189 accepted | Original rig, 10 | Revised rig, same 10 |
| --- | ---: | ---: | ---: |
| Time from highest hand midpoint to impact | 345 ms | 229 ms | 340 ms |
| Peak height over hips | 63.2 cm | 70.9 cm | 59.9 cm |
| Vertical travel relative to hips | 68.7 cm | 84.1 cm | 71.4 cm |
| Horizontal head travel relative to hips | 14.1 cm | 8.5 cm | 8.5 cm |
| Separation of hand landmarks | 12.4 cm | 8.2 cm | 8.2 cm |

[See the rejection counts and 10th, 50th and 90th percentiles](../examples/omniverse/scenes/motion-summary.json). The rig samples are the ten training 7-iron strikes. We compare unpaired distributions. Joint 12 is a head proxy and the wrist centers may differ from the recorded hand landmarks. Each swing has equal weight, so golfers with more attempts contribute more.

The 7-iron experiment moves the transition earlier by 15–220 ms and lowers the grip, hosel and head together by up to 24 cm near the top. It keeps the original motion for the last 45 ms before contact and through follow-through. These are exploratory ranges chosen after inspecting the reference summaries. A closer median describes the fit to that sample only. The revised 10th–90th percentile for hand timing is 288–419 ms, narrower than the observed 241–514 ms. Head motion remains too uniform. No recorded pose, image or individual likeness drives the animation.

## Reproduce the examples

Use Python 3.13 and the repository root. A fresh output directory prevents accidental overwrites. The six plans contain synthetic poses only. They can recreate the impact stages without a GPU, a motion dataset or an Arc Lab installation.

```sh
python -m pip install -r requirements.txt usd-core==26.11
python - <<'PY'
import json, zipfile
from pathlib import Path
from vision.omni_pilot import export_usd
out = Path('private/scene-review')
out.mkdir(parents=True, exist_ok=False)
with zipfile.ZipFile('examples/omniverse/scenes/six-plans.zip') as archive:
    for name in archive.namelist():
        export_usd(json.loads(archive.read(name)), out / (Path(name).stem + '.usdc'))
PY
python -m vision.measurement_splits examples/omniverse/scenes/planned.jsonl
python -m unittest discover -s tests -p 'test_omni*.py'
```

Rows are zero-based. The archive includes 0 (range driver), 7 (indoor 7 iron), 10 (9 iron in rough), 25 (bunker wedge), 34 (range whiff) and 71 (fairway 7 iron). Each plan includes 16 frame groups and eight sharp samples per group. For an authorized RTX run, follow the [Kit instructions](OMNIVERSE.md) and include `omni_golfer.py` with the other three renderer modules. Keep answers on the evaluation host. Only blinded RGB and allowed capture metadata may enter the detector.

To build fresh plans, use Node 24 and [Arc Lab at 9087c1d](https://github.com/ichen27/arc-lab/tree/9087c1dcbf640d5dae9004cbb33840ba2e3c87f7) with its npm dependencies installed. Set `ARC_LAB_ROOT` to that checkout. The engine index range starts at 713856 and excludes trajectories shorter than 2.01 seconds. Run the reference audit only with a local manifest whose columns include `shot`, `golfer`, `front_impact_unix_s` and a relative `imc_file` path inside the dataset.

```sh
mkdir -p private
node vision/omni_events.mjs > private/scene-events.jsonl
python -m vision.omni_scenes private/scene-events.jsonl private/roster
python -m vision.omni_scenes private/scene-events.jsonl private/fairway \
  --row 71 --arc "$ARC_LAB_ROOT" --samples 8 --usd --motion
python -m pip install h5py==3.16.0
python -m vision.omni_reference "$MANIFEST" private/reference-audit \
  --events private/scene-events.jsonl --arc "$ARC_LAB_ROOT"
```

## Before scaling up

1. **Collect three distinct sets.** Keep a licensed development library for fitting motion and appearance, separate phone recordings for model selection, and an untouched final phone test with unseen golfers, venues and sessions. Group alternate cameras, edits, augmentations and rerenders of one swing. Reserve left-handed swings, beginners, different builds, short games, unusual tempos, poor strikes and true negatives across the sets. Record permissions and restrictions per source.
2. **Measure what the phone sees.** Film a calibrated target and known ball at each lens, distance, frame rate and crop. Measure apparent ball diameter, rolling shutter, streak length, sharpness, noise, flicker, exposure, white balance and codec artifacts. Capture daylight, long shadows, shade, backlighting, projected screens, dark clothing, glare and clutter. Compare real and rendered crops at native size.
3. **Measure the player and club together.** Use synchronized high-speed cameras for the shaft, hands, face, ball and turf. Fit both hand constraints and check foot slip, joint limits, shaft length, face alignment, contact order, divot onset and debris timing from a withheld view. Use licensed human scans and measured club meshes with the appropriate lengths, finishes and head dimensions. Retain uncertainty when an occluded face cannot be reconstructed.
4. **Test transfer.** Freeze the benchmark before model selection. Compare real-only, synthetic-only and mixed training with matched starting weights, update counts and inference budgets. Run the [combined split and file check](MEASUREMENT-SPLITS.md) across all sources after capture. Score blind RGB on [independent attempts](MEASUREMENT-STANDARD.md), counting misses, false triggers per recorded minute, returns, signed and absolute errors, and coverage by club, light, lie, golfer and venue. Use confidence intervals grouped by golfer or session. Expand only if the mixed model improves the predeclared phone metrics without worsening the agreed limits on misses and false triggers.

Only synthetic assets and aggregate development statistics accompany this study. The external dataset retains its own terms. No participant footage, identifiers, body records, launch measurements or private answers are distributed here.
