# Lead-side close-up

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

Choose **Lead side** for Range, Course, Closest to the Pin or Shot Lab. It tracks a white regulation ball and the approaching clubhead, then replays a short sequence around departure. Select **Foam** for a placement check and burst replay with a white or orange practice ball. Foam keeps visible clubhead points for replay. It leaves launch, club delivery and spin estimates blank. The camera is across from the player and a little ahead of the ball, looking down at the mat. For full-body replay, select [Behind](WHOLE-SWING-IOS.md).

See [neural refinement and its paired results](STRIKE-NEURAL.md) for the optional ball, club, optical confidence, speed and spin models. The original geometric and ridge baseline is documented below.

## Set up a physical trial

1. On **Play**, choose the game or **Shot Lab**. Under **Position**, tap **Lead side**, then **Set up camera**. Mount the phone securely outside the swing and flight path. Turn its top edge left. Use the wide rear camera in bright light. The exposure display is the device reading, which can lag the individual frame.
2. For a starting point, put the lens around 1.6 m above the ball, roughly 1 m across the target line and 40 cm downrange. Aim down about 58°. Keep the phone's long edge parallel to the target line. The camera looks across the line at a point **ahead** of the ball. Turning it back to point directly at the ball changes the direction reference. Use another location if equipment or the player would enter the swing or shot path.
3. Confirm the arrow points along play. Place the ball about one third of the way across the preview, leaving the other two thirds for flight. Move the box over the hitting area. In **Setup**, enter the lens height above the mat in centimetres and the gap under the ball in millimetres. Use 0 mm for a ball on the mat. For **Mark aim**, tap a point near the ball, then a point toward the target. The measured mat line orients the colored walls and sets left or right travel. The launch calculation still requires a square physical mount. A ring can appear before alignment. Choose the club, correct tilt and roll, tap **Start** and wait for a fresh **Ready**. Check for 240 fps, short exposure near 1/6000 s and a level mount. At 120 fps the camera can record fewer positions and optical spin is disabled.
4. Open **Setup** for mounting tips and optical options. For ordinary balls leave **Asymmetric dots** off. Enable it only for irregular, high-contrast, widely distributed dots. Lines, repeated logos and symmetric patterns can alias. The optical estimator only accepts sufficiently supported rotation tracks. Check the source beside the reading.
5. Regulation play and Shot Lab save every triggered burst, including no-reads. Allow about 27 MB per event. Retry a failed save before swinging again. **Save every burst** is optional for foam review. When off, use **Save burst** before the next swing. Find the original frames in **Sessions → Saved impacts**. If no burst triggered, tap **Keep last 6s** promptly while live and find the unscored video in **Sessions → Clips**. Review pauses capture. Return to live and wait for Ready before hitting again.
6. Match every attempt against an independent launch monitor in order, including misses and practice swings. Note the club, ball markings, mount, lighting and any swing without an event. Check the horizontal offset against impact tape or another independent mark. Keep several shots from a later session for validation.

A missed trigger produces no automatic burst. A departure without enough sharp samples shows **No read**. Moving the phone, a large timestamp gap or a misaligned mount clears tracking. A ball pickup can also cause a no-read. Regulation attempts appear in the session. Only a saved shot with a supported launch and spin can advance play. Shot Lab keeps the readings without scoring a game.

## Ground and live detection

The Lead and [Trail-side impact](TRAIL-IMPACT.md) setups project the hitting box, its grid and two vertical walls onto the camera image using the measured field of view, tilt and roll. Lead starts with a suggested 160 cm lens height and remembers edits. The closer Trail camera uses its prescribed 120 cm height and 19.12° heading. Recheck height and aim after moving the phone. The default tee gap is 35 mm for Driver and zero otherwise.

The dashed outline is the actual search boundary for the ball center. The detector ignores candidates in excluded corners of the old square. The arrows and walls shift to the resting ball without moving that search area. A solid outline indicates a stable, eligible placement. Wait for **Ready** before swinging. Airborne tracking uses the rest of the frame.

**Estimated ground** shows a connected patch of similar brightness near the box on an assumed level surface. The estimate updates from new frames. It cannot measure terrain depth or distinguish every mat from nearby objects. Check the lens and tee if the apparent ball size disagrees with the setup. After the ball settles, a blue ring can mark a moving club edge. Keep the club clear until the ball locks. Missing points mean the camera has insufficient evidence.

## Reading the result

- **Orange** marks a detected ball. **Blue** shows observed clubhead positions. White shows a visible shaft segment when supported. Step frame by frame around departure in **Review frames** or **Saved impacts**. The first moving frame is a useful review point. The actual contact can occur between exposures.
- Speed, elevation and direction are fit from timestamps, ball centers, apparent diameters, lens field of view and gravity. Scale assumes a 42.67 mm regulation ball. Positive direction means right of the target. At least four airborne samples and a well-constrained fit are required. The model uses a 3 ms scan assumption at 240 fps. Shutter duration and row readout are different quantities.
- Club speed and path use a fitted arc through approach detections. Face angle and horizontal offset use the visible leading edge. The offset is relative to its apparent center, which can differ from the actual sweet spot. [Horizontal delivery](HORIZONTAL-DELIVERY.md) can infer additional quantities such as attack, dynamic loft and vertical contact from the selected club and available evidence. Check the source label. Unsupported fields stay blank.
- Optical spin fits the motion of markings on a sphere with a transverse rotation axis. Otherwise the app estimates rpm and axis using the available launch, club, face and horizontal contact cues. The source is shown with each result. A launch outside supported estimates may have no carry. Strong curvature, low-spin drives, scuffs and off-center strikes warrant particular caution. Carry and lateral landing are simulated in still air.
- The long-axis alignment assumption matters. The camera can be forward of the ball as long as its horizontal image axis stays parallel to the target. A yaw error biases left/right direction. An angled single view also mixes vertical and lateral motion, especially on short tracks.

## Pipeline and saved evidence

[Camera](../iOS/App/StrikeCamera.swift) supplies 960 × 540 luma planes in native orientation at the sensor timestamps. [Ball tracking](../iOS/App/StrikeTracker.swift) uses bright runs, radial edge fits and a stationary reference. [Club tracking](../iOS/App/StrikeClub.swift) uses moving leading edges and time-based arc fitting. These are geometric image detectors. [Launch](../iOS/App/StrikeLaunch.swift) resolves subframe impact using a perspective model. [Optical spin](../iOS/App/StrikeRotation.swift) checks observed marks against competing 3D rotations. [Learned corrections](../iOS/App/StrikeAnalysis.swift) use small ridge regressions trained on rendered detections. Only a successful launch and a supported spin source enter the shared flight engine.

Each saved Lead event in the app's **Files → Strike** directory contains `capture.json` and `frames.gray`. The JSON records the device clock, camera geometry, raw ball positions and available estimates. New on-device captures include the entered lens and tee heights and any marked mat points. The frame stream is tightly packed unsigned 8-bit luma in timestamp order. Foam detection also uses the live red chroma channel to highlight warm-colored balls against green mats. The saved frames preserve original brightness only, and the JSON records the selected foam profile. Preserve the original files for future comparisons. These files are private and excluded from the public tests.

## Held-out simulation

These results cover the original geometric and ridge baseline. They do not validate the newer delivery estimates or gameplay on a phone.

The main run used 240 fps, 58° down and a 1/6000 s exposure. One pass requires all three launch errors to be within 3 mph for speed, 1.5° for elevation and 1.5° for direction on the same attempt. Every no-read counts against this rate. A trigger alone is insufficient. [Full results and paired checks](../examples/strike/synthetic-results.json) include mean absolute errors and 90th percentiles on returned readings, plus Mac processing times. The inference process received no reference measurements.

| Panel | Attempts | Events | Launch reads | Passes | Outside tolerance | No launch |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Regulation | 480 | 478 | 447 | 420 | 27 | 33 |
| Difficult regulation | 120 | 119 | 92 | 81 | 11 | 28 |
| Foam, unsupported | 120 | 120 | 107 | 50 | 57 | 13 |
| Whiffs | 120 | 0 | 0 | — | 0 false launches | 120 |

Across the 447 core launch readings, mean absolute errors were 1.06 mph, 0.19° elevation and 0.21° direction. All 339 returns at least 1° from straight had the correct side in these aligned scenes. Estimated carry had 5.28 yd mean absolute error over 443 projections. This compares the simulated flight of the detected launch with a simulated reference flight. The two share flight assumptions and no physical ground truth.

Core club speed and path returned on 437 swings, averaging 2.07 mph and 1.52° absolute error. Projected face returned 345 times at 0.85° and horizontal contact 335 times at 3.25 mm. Visible edge positions depend on head geometry, which is simplified in this experiment. Neither vertical contact nor attack angle was measured.

The optical detector accepted 88 of 334 marked core shots. Mean errors on those 88 were 20 rpm and 3.17° of axis. No unmarked clip produced an optical reading. Inferred spin on 355 shots averaged 584 rpm and 13.17° of axis error. Across spin sources driver axis was particularly weak at 30.97° mean absolute error, compared with 4.17° on irons and wedges. Optical and inferred subsets differ in speed, spin, club and marking visibility. Their errors cannot be treated as a head-to-head comparison.

| Same first 120 core swings | Launch passes | Face returns | Horizontal contact returns | Optical returns |
| --- | ---: | ---: | ---: | ---: |
| 58°, 1/6000 s | 107 | 92 | 91 | 29 |
| 45°, 1/6000 s | 106 | 34 | 33 | 49 |
| 58°, 1/1500 s | 76 | 64 | 63 | 0 |

Start at 58° for the joint club and ball trial. The lower angle returned more marked-ball optical measurements. This experiment did not include arbitrary yaw, phone vibration, real turf clutter, real club geometry or misalignment of the target line. The two tested angles do not establish a universal optimum.

## Reproduce the synthetic trial

Use a Mac with Swift, Python 3.13, the project's development requirements and OpenCV from the vision environment. Invoke these commands at the repository root. The executable reads only frames, frame rate, exposure, tilt, field of view and a noisy tap. It never reads club, shot ID, spin, impact time or reference launch. The renderer supplies labels for scoring in a separate process. Run and score only fresh output paths.

```sh
D=private/strike-v1
mkdir -p "$D"
bash iOS/Tools/strike-audit.sh "$D/audit"
python -m vision.strike_benchmark run "$D/audit" "$D/train45.jsonl" --split train --core 400 --tilt 45
python -m vision.strike_benchmark run "$D/audit" "$D/train58.jsonl" --split train --core 800 --tilt 58
python -m vision.strike_benchmark fit "$D/train45.jsonl" "$D/train58.jsonl" > "$D/StrikeFit.json"
python -m vision.strike_benchmark run "$D/audit" "$D/dev.jsonl" --split dev --core 120 --fit "$D/StrikeFit.json"
python -m vision.strike_benchmark score "$D/dev.jsonl"
```

Set `STRIKE_FIT` to the absolute path of the version 1 JSON and optionally set `STRIKE_NETWORK_DIR` for the [neural refinements](STRIKE-NEURAL.md). See the [required companions](HORIZONTAL-DELIVERY.md#horizontal-capture-exports). Without those exports the geometric trackers still run. Supported optical spin takes priority. For unmarked shots the app prefers calibrated club estimates when available, then a supported impact fit, with launch-only models as a fallback. Keep private exports and real swings outside Git.

The [renderer](../vision/strike_scene.py) varies club motion, impact offset, lighting, material, mark layout, camera position, rolling scan, exposure and subframe timing. It streams 60 frames per trial. The 400 shots at 45° repeat the first 400 of the 800 training shots at 58°. The split boundaries use disjoint shot seeds. The main trial uses `--split test --core 480`. The paired checks change one setting on the same first 120 core shots and 30 per other panel with `--tilt 45` or `--shutter 1500`. The default is 58° and 1/6000 s. The optical check is enabled on every simulated clip, including plain controls. This is a separate camera experiment from the [rear-camera benchmark](LAUNCH-BENCHMARK.md). Its synthetic results cannot establish device accuracy.
