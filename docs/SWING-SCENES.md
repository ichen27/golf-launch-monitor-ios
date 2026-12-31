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

For new inspections use [the archived Rust stills API](../rust/lead/src/venue/omni_stage/review/stills.rs), `review::stills::render_archived(folder, mode, frames, port)`. The folder holds `plan.json`, `materials.json`, the HDR maps under `maps/` and either `impact.usdc` or `motion.usdc`. The `Sharp` mode schedules each exposure sample. `Look` uses the integer frames and `Motion` selects five swing poses by default. Each request needs a local [Kit service](LEAD-CAMERA.md). OpenUSD checks cover the time offsets, lighting and material overrides. Rendering on RTX hardware and appearance relative to the [original Cycles preview](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/cec19469e8f970729d14cfdd648ba89f1b41f364/vision/omni_cycles.py) remain unverified.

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

The archived scene planner now lives in [Rust](../rust/lead/src/venue/omni_stage/scenes.rs). Node runs the original engine. The first command compares all 252 assignments with the published schedule and checks the split boundaries. The optional private comparison uses `MANIFEST` for the original HDF5 development CSV and `ARC_LAB_ROOT` for an Arc Lab checkout with Node dependencies installed.

```sh
cargo test --manifest-path rust/lead/Cargo.toml --locked --release --lib venue::omni_stage::scenes::tests::
node vision/omni_events.mjs > "$work/events.jsonl"
cargo run --locked --manifest-path rust/lead/Cargo.toml -- omni-reference "$MANIFEST" "$work/reference-audit" --events "$work/events.jsonl" --arc "$ARC_LAB_ROOT"
```

Use an existing private working directory and a fresh output path. [The historical source](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/cec19469e8f970729d14cfdd648ba89f1b41f364) records the older stage and motion export commands.

## Before scaling up

1. **Collect three distinct sets.** Keep a licensed development library for fitting motion and appearance, separate phone recordings for model selection, and an untouched final phone test with unseen golfers, venues and sessions. Group alternate cameras, edits, augmentations and rerenders of one swing. Reserve left-handed swings, beginners, different builds, short games, unusual tempos, poor strikes and true negatives across the sets. Record permissions and restrictions per source.
2. **Measure what the phone sees.** Film a calibrated target and known ball at each lens, distance, frame rate and crop. Measure apparent ball diameter, rolling shutter, streak length, sharpness, noise, flicker, exposure, white balance and codec artifacts. Capture daylight, long shadows, shade, backlighting, projected screens, dark clothing, glare and clutter. Compare real and rendered crops at native size.
3. **Measure the player and club together.** Use synchronized high-speed cameras for the shaft, hands, face, ball and turf. Fit both hand constraints and check foot slip, joint limits, shaft length, face alignment, contact order, divot onset and debris timing from a withheld view. Use licensed human scans and measured club meshes with the appropriate lengths, finishes and head dimensions. Retain uncertainty when an occluded face cannot be reconstructed.
4. **Test transfer.** Freeze the benchmark before model selection. Compare real-only, synthetic-only and mixed training with matched starting weights, update counts and inference budgets. Run the [combined split and file check](MEASUREMENT-SPLITS.md) across all sources after capture. Score blind RGB on [independent attempts](MEASUREMENT-STANDARD.md), counting misses, false triggers per recorded minute, returns, signed and absolute errors, and coverage by club, light, lie, golfer and venue. Use confidence intervals grouped by golfer or session. Expand only if the mixed model improves the predeclared phone metrics without worsening the agreed limits on misses and false triggers.

Only synthetic assets and aggregate development statistics accompany this study. The external dataset retains its own terms. No participant footage, identifiers, body records, launch measurements or private answers are distributed here.
