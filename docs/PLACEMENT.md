# Choosing a camera position

For club delivery, contact and spin, see the [matched unmarked-ball study](IMPACT-VIEWS.md). The recommendations below focus on ball tracking.

See [training coverage](TRAINING-COVERAGE.md) for current split requirements. Published results and archives use their original generators.

[Download the interactive study](../examples/placement.html) and open it locally in a browser. Pick any cell and play the indoor driver or outdoor iron. The [four-camera video](../examples/placement.mp4) shows six strikes and one practice swing at 40× slow motion, using the native 960 × 540 image in each quadrant. Gold marks show tracked centers, and the estimates appear after the burst. These examples come from the initial grid. Each camera processes its own images independently.

## Decision for phone testing

Start with a **45° rear offset and a lens 30 cm above the mat** for a low setup. At a horizontal distance of 2.5 m that places the phone about 1.77 m behind the ball and 1.77 m across from it on the side opposite the golfer. Aim slightly downrange, keeping the resting ball in frame. Compare that with 90 cm at 45° and 60°. For a setup constrained to the target line, try 90 cm. Keep the mat as the ground reference for every height.

At a fixed 10 cm, moving around the ball from 0° to 45° added 69 passes on the same 126 strikes. Raising the 45° view from 10 to 90 cm added only three. A ball moving almost straight away from the camera changes size slowly. A diagonal view also exposes motion across the frame. At 90° the ball can exit the image earlier. The grid tests placement and the framing rule together. It does not isolate yaw or pitch independently.

## Confirmation on fresh synthetic swings

| Lens | Angle from behind | Indoor / 63 | Outdoor / 63 | All / 126 | No reading | Median speed error (mph) | Median launch error | Median direction error |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 90 cm | 45° | 63 | 63 | 126 | 0 | 0.41 | 0.32° | 0.16° |
| 90 cm | 60° | 63 | 63 | 126 | 0 | 0.17 | 0.28° | 0.12° |
| 30 cm | 45° | 62 | 63 | 125 | 0 | 0.45 | 0.28° | 0.16° |
| 10 cm | 45° | 60 | 63 | 123 | 0 | 0.36 | 0.28° | 0.14° |
| 20 cm | 90° | 61 | 61 | 122 | 3 | 0.11 | 0.24° | 0.14° |
| 90 cm | 0° | 47 | 55 | 102 | 5 | 1.51 | 0.60° | 0.08° |
| 10 cm | 0° | 26 | 28 | 54 | 1 | 3.48 | 0.70° | 0.16° |

A pass requires absolute errors at most 3 mph in speed and 1.5° in each angle. A missed reading counts as a failure. Medians use absolute errors on returned readings. Each position had zero false triggers on 14 practice swings. There were 24 synthetic strikes above 140 mph. These are matched trials, so there are 126 distinct strikes in this table. A one-shot gap cannot establish a superior height.

The [stress tests](../examples/placement/stress.json) expose dependence on calibration. Increasing the supplied camera eye and aim coordinates by 2% reduced the 90 cm, 45° pass count to 125. Decreasing them by 2% reduced it to 84. Ignoring sensor row timing reduced it to 37. Multiplying decoded pixel values by 0.8 reduced it to 120. These perturbations act separately. Some helped the low rear view because a bias can partly cancel another error. A brightness change alone does not reproduce a dim room.

## Experiment design

- Train one BallNet on 432 clips, 12 at each placement. Half used perturbed historical launch conditions from earlier dates. The other half used synthetic conditions. The newest date was excluded from flight fitting and training. Neither session nor selected club identifies a golfer or controls the visual club. The model learned from 44,552 RGB crops including 17,816 positives.
- Replay 54 new synthetic strikes and six misses at all 36 placements. Match launch, room, clothing, horizontal distance, shutter phase, exposure, noise seed and optical parameters across the grid for each swing. The same golfer proxy stands on one side. The 0° to 90° arc runs toward the opposite side. Use a horizontal radius of 2.35–2.65 m. Aim 0.72 m times the sine of the angle downrange and 32–42 cm above the mat, with small lateral variation.
- This was a development grid. A bright pre-impact distraction on one drive led to a check for alignment with the resting center. Recompute every cell after that change. Seven cells passed 54 of 54. See [all grid results](../examples/placement/grid.summary.json).
- Freeze the model and association rules. Rank cells by passes, then fewer false triggers, then more passes under +2% scale error, then smaller angle and lower height. Take the first three, the strongest low (at most 20 cm), side and rear cells, and the 10 and 90 cm rear controls. Remove duplicates. Evaluate all seven on 140 fresh synthetic swings per placement. See [confirmation results](../examples/placement/confirm.summary.json). Error arrays give speed, launch, direction and impact frame in order.
- The network sees RGB crops only. A tracker links detections and fits a geometric launch using the camera calibration, sensor row timing and the known mat origin. It requires five flight points. No residual correction from the earlier rear-only experiment is used. The new scores cannot be compared directly with that experiment. The golfer, scenes and shot distributions still share the same generator across splits.

## What matches physical references

- **Ball.** The simulated ball is 42.67 mm in diameter and weighs 45.93 g, the limits in the [USGA ball rules](https://www.usga.org/etc/designs/usga/content/rule-book/rule-14324.html). The shader shades 388 dimples, matching the count on one [Titleist ball](https://www.titleist.com/product/pro-v1/T2029S-H67.html). Its staggered bands and alignment stripe are generic. Dimple shading does not alter the silhouette or aerodynamic coefficients.
- **Clubs.** The driver uses a clipped ellipsoid, a 203 g mass and a 58.5° shaft inclination, informed by [PING driver specifications](https://ping.com/en-us/golf-clubs/drivers/g440-max-driver). The iron and wedge have tapered blades, different toe heights, grooved faces, hosels and grips. The 62° iron inclination and approximate shaft lengths use [PING iron dimensions](https://ping.com/en-us/golf-clubs/irons/g440-hl-iron) as a scale reference. Club loft and motion are inferred from launch. Head masses for iron and wedge, impact response, shaft paths and tee heights are assumptions. The scene does not model hand motion, flex, compression or turf contact.
- **Environment.** The bay has a 2.5 m target distance, 6.9 m width and 3.6 m ceiling. The field has procedural trees, flags, turf and range markings. Both include a mat, shadows, spare balls and a simplified lower-body obstruction. These scenes have limited diversity and no measured room lighting. No net rebound is simulated.
- **Lens.** The renderer uses perspective, first-order radial distortion, vignetting, five temporal samples per exposure, rolling row timing, optical softness, noise and JPEG compression. Frames are 960 × 540 at 240 fps. [Apple lists 1080p at up to 240 fps for the iPhone 16 Pro](https://support.apple.com/en-us/121031). This study uses a smaller working resolution and generic assumptions. Focal length is 805–925 pixels, row readout 1–3.6 ms and exposure 0.35–1.35 ms indoors or 0.18–0.8 ms outdoors. It does not reproduce a particular phone sensor, stabilization crop, autofocus, HDR or video codec.

## Reproduce

Use the environment in [the vision guide](VISION.md). Install FFmpeg with libx264 for the optional video. Use fresh folders and allow about 10 GB for clips. An optional authorized export can be supplied with `--source private/shots.csv` on **all three** placement commands to use the mixed-data design. Without that flag the run uses only synthetic inputs. The reported run used Apple M4 with `--device mps` on the detector command. Training and hardware can change which poses qualify.

```sh
python -m vision.placement private/rig/train train 432
python -m vision.field_render private/panels train 928 --full
python -m vision.field_render private/panels test 928
python -m vision.detect private/rig/train private/rig/ball.pt --epochs 22 --coverage private/panels
python -m vision.placement private/rig/grid grid 60
python -m vision.compare private/rig/grid private/rig/ball.pt private/rig/grid.json
python -m vision.placement private/rig/confirm confirm 140 --poses $(python -m vision.shortlist private/rig/grid.summary.json)
python -m vision.compare private/rig/confirm private/rig/ball.pt private/rig/confirm.json
python -m vision.stress private/rig/confirm private/rig/ball.pt private/rig/stress.json
python -m vision.report private/rig private/placement.html
python -m vision.multiview private/rig private/placement.mp4
bash ci/run.sh
```

For unlabeled inference use `python -m vision.infer private/burst private/rig/ball.pt` with the PNG format in the vision guide. Add `k1` for radial distortion and `readout` in seconds to camera.json. Both default to zero. Omit the older correction file. Private weights, original records and generated training clips remain outside Git.

## Real-world test still required

Measure the intended phone's intrinsics, frame timing, readout direction and duration at the actual recording mode. Use a flat reference of known dimensions on the mat. Record synchronized phone and launch-monitor shots, preferably from multiple mounts simultaneously. Otherwise randomize mount order within each golfer and setting. Include left- and right-handed players, misses, low light, bright clutter and fast drives. Record verified club and golfer separately. Hold out entire golfers and venues, and count no-reads, false triggers and errors by environment before choosing a production mount.
