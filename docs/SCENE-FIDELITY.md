# Dimple swing and camera study

[View the subsequent NVIDIA L40 renders](OMNI-RTX.md) for the corrected sole geometry, 1080p swing, exposure comparison and remaining limitations.

[Watch the 15-second review](../examples/omniverse/fidelity/review.mp4) · [Download the editable swing](../examples/omniverse/fidelity/course-swing.zip) · [Inspect the unlabeled impact clip](../examples/omniverse/fidelity/impact-240fps.mp4)

![A dusk range, cool simulator, sand shot, heavy iron, strike and miss](../examples/omniverse/fidelity/scenes.jpg)

This is a rendering experiment. The six examples come from the training portion of the [synthetic schedule](SWING-SCENES.md). No model was trained and no device accuracy was measured. The render path here used OpenUSD and Blender 5.2.1 Cycles on CPU. The [earlier RTX pilot](OMNIVERSE.md) predates these changes. This revision still needs a Kit run on NVIDIA hardware.

## What to look for

1. **Scenery.** Look for the change in reflections between the open range and the enclosed simulator. [Limpopo Golf Course](https://polyhaven.com/a/limpopo_golf_course) and [Sunset Fairway](https://polyhaven.com/a/sunset_fairway) provide distant light and scenery. The floor, screen, net supports, mat and golfer have 3D geometry. The daylight presets reuse a panorama with different intensity and orientation. The near ground can meet the panorama at a visible seam. The indoor screen reuses the daytime image. See [map sources, authors and licenses](../examples/omniverse/fidelity/maps/SOURCES.md) and [file hashes](../examples/omniverse/fidelity/maps/SHA256SUMS).
2. **Equipment.** The 13 [club profiles](../rust/lead/src/venue/omni_stage/equipment.rs) use the published dimensions below. Inspect the metal, scuffs, sole, shaft steps, grip wrap and socket. The original head shapes are approximations. We have no manufacturer CAD or scans of the actual clubs.
3. **Movement.** Of 200 selected indoor 7-iron attempts from [MultiSenseGolf](https://doi.org/10.7910/DVN/LCCLLW), 176 from 23 golfer groups passed the motion screen. Three aggregate profiles drive hand height, pelvis movement, head sway and timing. The rig keeps the synthetic club path through the final 45 ms. Both hands stayed on the grip with fixed arm lengths across 7,240 sampled poses in 40 variations. The [reach assessment](OMNI-MOTION.md) covers right-handed 7 irons only. The clothed procedural golfer still needs independent checks of joint motion and additional body types. The drivers and wedges use authored movement.
4. **Ground contact.** Compare the last two panels. Row 72 moves the club path 16 cm away from the ball. Turf can move in both shots. A detector that keys on debris could score a miss. The [swept club check](OMNI-CONTACT.md) drives brush marks, cuts and sand ejection. Fragment trajectories are visual approximations. The soil does not exert forces on the club. The [audit of 252 attempts](../examples/omniverse/fidelity/ground-audit.json) found 116 excessive mat overlaps and 11 excessive soil overlaps. Only 125 passed this geometric screen, including 84 of 168 training rows. Keep the other splits reserved. The phone exporter blocks failed contact records. Passing this screen alone cannot qualify a clip for training.
5. **Camera.** The clip uses 128 sharp samples for 16 frames. Fourteen development recordings supplied the 240 fps cadence, 0.999 ms shutter and ISO 3432 metadata. The example uses an app estimate of 677.27 px focal length at half resolution. Scan time (2.5 ms), distortion, optical blur, color and noise remain assumptions. See the [camera model](OMNI-PHONE.md) and [encoded stream check](../examples/omniverse/fidelity/phone-quality.json). This 960 × 540 H.264 file has zero identical adjacent frames. Codec error measures the encoding step alone.

![A sharp sample and simulated phone frame, including magnified crops](../examples/omniverse/fidelity/phone-comparison.jpg)

The left panel is one point in the sampling interval. The right panel integrates eight samples according to row exposure, then applies the camera response and video codec. The crop follows the synthetic ball for inspection. Only the plain impact MP4 or its decoded frames should reach a blind evaluator. Keep the montage, plan, answers, filenames with shot information and diagnostics separate.

## Equipment references

| Club | Reference | Use in this study |
| --- | --- | --- |
| Driver | [PING G440 MAX](https://ping.com/en-us/golf-clubs/drivers/g440-max-driver) | 10.5°, 58.5° average lie, 46 in ALTA configuration, 460 cm³ crown shell |
| 3W and 5W | [Titleist GT3](https://www.titleist.com/golf-clubs/fairways/gt3) | 15° and 18°, 56.5° and 57.5° lie, 43 and 42 in |
| 4–9 iron, PW, GW | [TaylorMade P790, 2025 US specifications](https://www.taylormadegolf.com/on/demandware.static/-/Sites-TMaG-Library/en_US/v1788581399472/docs/productspecs/2025/2025-P790-Sell-sheet.pdf#page=1) | The 7 iron uses 30°, 62.5° lie and 37 in. GW uses the AW row. |
| SW and LW | [Vokey SM10](https://www.titleist.com/golf-clubs/wedges/sm10) | 56.12 D and 60.08 M reference loft and bounce, 35.25 and 35 in |

To convert playing length to the modeled socket-to-butt span, subtract socket height divided by the sine of address lie. Assumed socket heights are 28, 21, 19 and 12 mm for driver, 3W, 5W and remaining clubs respectively. The midpoint of the hands sits 100 mm below the butt. Static loft stays in metadata. Dynamic orientation comes from the delivery. Bounce affects a local sole detail. The contact proxy omits that detail. These examples do not change [gameplay scale](GOLF-SCALE.md).

## Open the examples

Extract the entire swing ZIP, keeping `maps/` next to `course-swing.usdc`. Open the stage in an OpenUSD viewer, select `/World/Camera` and play 0–720 at 240 time codes per second. Impact is at 432. The 199 pose keys include extra samples from 420 through 444. This inspection camera tilts higher than the impact camera. Never reuse impact pixel labels for this view.

The [six impact plans](../examples/omniverse/fidelity/plans.zip) contain synthetic transforms for rows 0, 80, 25, 89, 71 and 72 in gallery order. Both 7 irons use the same reach correction. All six impact stages and the long motion stage passed [30 OpenUSD validators](../examples/omniverse/fidelity/stage-checks.json) with no missing dependencies. The maximum observed Blender clubhead translation difference from the 128 planned points in row 71 was under 0.0001 mm. This measures transport of the programmed geometry, without implying that a real club followed the path.

## Rebuild an impact stage

Use `pilot::export_usd` with the original plan and local asset directory. The [stage builder](../rust/lead/src/venue/omni_stage.rs) emits a portable OpenUSD text layer and `stage_maps` copies its texture inputs. The following checks run against the preserved geometry. The phone command expects the complete set of returned sharp PNGs and a `plan.json`.

```sh
cargo test --manifest-path rust/lead/Cargo.toml --locked --release --lib venue::omni_stage::tests::
cargo run --locked --manifest-path rust/lead/Cargo.toml -- omni-phone private/camera/iron private/camera/phone
```

## Generate new motion and labels

The [scene builder](../rust/lead/src/venue/omni_stage/scenes.rs) regenerates the 252 scene assignments with the JavaScript engine. The optional ground check uses `ARC_LAB_ROOT` and its Node dependencies. Keep the answer key separate from the pose plan. No rendered captures are produced by this check.

```sh
LEAD_GROUND_AUDIT=1 cargo test --manifest-path rust/lead/Cargo.toml --locked --release --lib venue::omni_stage::scenes:: -- --nocapture
```

[The historical source](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/cec19469e8f970729d14cfdd648ba89f1b41f364) preserves the earlier renderer setup and dataset export.

## Before training

Start with the 116 failed mat cases. Reconstruct the sole and tee height and constrain the approach against the measured mat. Recheck contact time, face, speed and hand alignment after any correction. Include sand strikes and misses in independent development and test groups. All four scheduled sand cases currently belong to training.

Capture real side and down-the-line strikes and practice swings in the actual phone mode. Include left-handed golfers, different clubs, skill levels, turf and lighting. Use calibration shots to estimate scan direction, readout, lens distortion, noise and blur. Reserve entire golfers, sessions and locations before tuning. Follow the [measurement protocol](MEASUREMENT-STANDARD.md) and [split checks](MEASUREMENT-SPLITS.md). Compare identical training budgets with and without synthetic clips, then evaluate on the same untouched phone attempts. Report missed shots and false triggers per attempt alongside supported launch and delivery errors. A gain confined to rendered clips is insufficient evidence for deployment.
