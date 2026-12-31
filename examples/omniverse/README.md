# Dimple in NVIDIA Omniverse

[Back to Dimple](../../README.md) · [Training sequences](#one-club-two-outcomes) · [Phone replay](#what-transferred-to-phone-video) · [Full swings](#what-the-full-body-renders-test) · [Impact masks](#where-is-the-ball-during-impact) · [Camera exposure](#how-the-shutter-changes-the-image)

## One club, two outcomes

On the first pass, a pitching wedge moves past a yellow ball with 42 mm of clearance beneath it. On the second, the wedge strikes a ball at 12 mm. Each row shows **Behind, Trail and Lead** in that order. Watch the space above the tee as the club leaves.

**Original training sequence** · [Watch the complete 14-second video](https://raw.githubusercontent.com/ichen27/physics-informed-ml-golf-sim/main/examples/omniverse/training/address.mp4)

![Three camera angles showing the practice pass and then the strike](training/address.gif)

**Same frames with added obstruction** · [Watch the complete 14-second video](https://raw.githubusercontent.com/ichen27/physics-informed-ml-golf-sim/main/examples/omniverse/training/cover.mp4)

![The same two passes with a moving patch covering part of the impact area](training/cover.gif)

The gray patch hides pixels for a controlled test. It never enters the 3D scene. The paired videos share every swing and camera position. The loops show excerpts around the two passes. Both movies slow the action to 1/24 speed near contact and enlarge the original 192 × 192 views.

### How the detector learns

1. **Render.** Isaac Sim 6.0.1 on an NVIDIA L40S rendered the ball, tee, club and turf from three cameras. Each attempt has 27 sampled poses, including 16 consecutive frames on a 240 Hz clock. Reusing stationary poses reconstructs the periods between swings.
2. **Split by session.** Each of 39 club labels contributes 15 training pairs, two development pairs and three test pairs. That gives 585, 78 and 117 pairs respectively. The two attempts, all three cameras and both obstruction conditions stay together.
3. **Learn from motion.** The baseline uses a single set of color, contrast and motion measurements, including change from a neighboring frame. The second model uses a history spanning 17 ticks. Each model fits 48 randomized decision trees to 303,199 sampled training rows. Both see the image measurements without club labels, tee heights or simulated contact times as inputs.
4. **Time the strike.** A separate optical check looks for the resting ball, an approaching club and outward motion. A detector can issue an alert without enough evidence to time the impact. At 240 Hz one frame lasts about 4.17 ms.

## What transferred to phone video

The original synthetic test has **156 strikes and 78 controls per camera**. The timing columns count all intended strikes, including misses. The last column shows the separate stress test on the same swings with the moving patch.

| View | Baseline detections | History model detections | Misses | Timed within one frame | Within one frame with patch |
| --- | ---: | ---: | ---: | ---: | ---: |
| Behind | 99/156 | 153/156 | 3 | 153/156 | 108/156 |
| Trail | 152/156 | 155/156 | 1 | 148/156 | 70/156 |
| Lead | 156/156 | 155/156 | 1 | 115/156 | 32/156 |

The history model raised no false alarms on the original panel. With the patch, it triggered on two of 78 Behind controls and none of the 78 controls in each other view. The short sequences cover about 7.3 minutes per camera. They cannot establish an hourly false-alarm rate for a practice session.

| Saved iPhone video | History model detections | Misses | False alarms on controls |
| --- | ---: | ---: | ---: |
| Behind | 1/18 | 17 | 0/14 |
| Trail | 3/44 | 41 | 0/17 |
| Lead | No matching recordings | — | — |

These 93 clips came from two previously studied visits. The detector received a saved ball position and missed 58 of the 62 visible strikes. Neither a fresh phone test nor an uninterrupted session was available. The experiment measures triggering and timing only. It provides no speed, spin or carry validation. [Aggregate scores by view](training/results.csv) · [Field protocol](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/5fb5d89f0a9a9aff82860af0f0e63f1c5f829090/docs/TEMPORAL-REAL.md)

### A separate indoor experiment

![Synthetic training examples of an orange ball, a white ball and empty ground on wood, rug and mat](../../docs/trail-room/synthetic-crops.jpg)

These training patches use eight **Blender Cycles** backgrounds with composited balls and clubs. They show why matching one room can be misleading. Adding room examples increased successful detections from 12/27 to 27/27 in the calibration set but reduced them from 12/23 to 8/23 on a later visit. A success here requires both the right starting ball and a confirmed departure. [Indoor protocol and follow-ups](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/5fb5d89f0a9a9aff82860af0f0e63f1c5f829090/docs/TRAIL-ROOM.md)

## What the full-body renders test

[![Full synthetic swing rendered on the fairway](rtx/swing.gif)](https://raw.githubusercontent.com/ichen27/physics-informed-ml-golf-sim/main/examples/omniverse/rtx/swing.mp4)

[Watch the 1080p swing](https://raw.githubusercontent.com/ichen27/physics-informed-ml-golf-sim/main/examples/omniverse/rtx/swing.mp4) · [Watch the four-part review](https://raw.githubusercontent.com/ichen27/physics-informed-ml-golf-sim/main/examples/omniverse/rtx/review.mp4) · [Eight original stills](https://raw.githubusercontent.com/ichen27/physics-informed-ml-golf-sim/4aa4d3d2812c61c2574be3a0c28576c8117815aa/examples/omniverse/rtx/stills.zip)

| Address | Downswing |
| --- | --- |
| [![Seven iron with the club behind the ball](rtx/address.png)](rtx/address.png) | [![Seven iron descending toward the ball](rtx/downswing.png)](rtx/downswing.png) |

The full swing contains 104 frames at 30 fps. Playback slows to one-eighth speed around impact. The right-handed seven-iron rig uses motion profiles derived from grouped [MultiSenseGolf](https://doi.org/10.7910/DVN/LCCLLW) measurements. The hands and grip are approximations. These are visual checks on an NVIDIA L40, separate from the cropped detector training run.

![Dusk driving range, indoor simulator, bunker and fairway rendered in Omniverse](rtx/gallery.jpg)

The range and simulator show how the same type of club reflects a different environment. The sand wedge and fairway iron show how the surface can hide the bottom of the head. A geometry audit found that 166 of 252 planned setups cleared the original lie after the sole revision. The other 86 needed an alternate surface and tee.

![Strike and practice swing on an alternate hitting strip](rtx/contact.jpg)

The strip sits 10 mm below the mat. The club can brush the surface on either pass. In the practice swing the head travels 16 cm farther from the ball, leaving it on the tee.

## Where is the ball during impact?

[![Dimple and Omniverse side by side with ball, head and shaft masks](rtx-review.gif)](https://raw.githubusercontent.com/ichen27/physics-informed-ml-golf-sim/main/examples/omniverse/rtx-review.mp4)

[Watch the 12-second comparison](https://raw.githubusercontent.com/ichen27/physics-informed-ml-golf-sim/main/examples/omniverse/rtx-review.mp4) · [Inspect a driver frame](rtx-driver.jpg) · [Per-frame results](rtx-report.json)

Dimple’s renderer is on the left and Omniverse RTX on the right. The lower panels enlarge the same region. Yellow marks ball coverage, blue the clubhead and purple the shaft. A driver strike, a seven-iron strike and a driver whiff each occupy 16 frames. The ball stays on the tee during the whiff. Agreement here checks the two simulated cameras against the same motion.

## How the shutter changes the image

![A single sharp sample and an integrated 1080p exposure with magnified ball detail](rtx/exposure.jpg)

The sharp sample freezes the ball. The simulated phone integrates eight samples over 0.999 ms, then compresses the result. Step through the [1080p burst](https://raw.githubusercontent.com/ichen27/physics-informed-ml-golf-sim/main/examples/omniverse/rtx/native-240fps.mp4) and [540p burst](https://raw.githubusercontent.com/ichen27/physics-informed-ml-golf-sim/main/examples/omniverse/rtx/phone-240fps.mp4) frame by frame. At 240 fps the 16 frames last only 67 ms.

The median edge width at a common 960 × 540 resolution was 2.52 pixels across 14 phone clips, 4.21 pixels in the 540p render and 4.36 pixels in the 1080p render. More source pixels alone did not close the gap. The scenes differ, so this comparison cannot isolate the lens, textures or sensor processing.

## Sources and reproduction

- [Continuous sequence generation and training](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/5fb5d89f0a9a9aff82860af0f0e63f1c5f829090/docs/TEMPORAL-CAMERA.md) documents the offline experiment, split and scoring steps. The movies are presentation exports. They omit the original training arrays, private recordings, answer keys and fitted weights.
- [Full swing, geometry and shutter study](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/4aa4d3d2812c61c2574be3a0c28576c8117815aa/docs/OMNI-RTX.md) includes an editable OpenUSD stage, capture manifest and rendering commands. [Impact pilot](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/4aa4d3d2812c61c2574be3a0c28576c8117815aa/docs/OMNIVERSE.md) covers the two renderers and visibility masks.
- [Four environments](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/5fb5d89f0a9a9aff82860af0f0e63f1c5f829090/docs/OMNIVERSE-VENUES.md) and [Arc Lab impact through rollout](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/5fb5d89f0a9a9aff82860af0f0e63f1c5f829090/docs/FAIRWAY-DIVOT.md) document later studies with a different golfer. Their private rig and footage are excluded.
- [Texture, lighting and panorama credits](fidelity/maps/SOURCES.md) · [Project rights](../../README.md#rights-and-third-party-materials)
