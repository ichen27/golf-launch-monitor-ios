# Measuring club delivery and spin from a rear camera

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

See [training coverage](TRAINING-COVERAGE.md) for current split requirements. Published results and archives use their original generators.

[Open the offline report](../examples/motion/index.html) by downloading it and opening it in a browser. Pick a swing, change the camera and step through the frames. Blue points follow the head before impact. Green points follow the ball after launch. The replay uses compressed previews. The magnified details use crops from the original 1080p frames.

This historical experiment used synthetic swings. Rust now replays the archived results. The camera geometry is known, the clips are short and the dotted texture is custom. The iPhone prototype has no validated club or spin readings. Use the results to plan a physical test.

## Full-frame findings

The final test randomized rear offsets from 35° to 55°, lens heights from 70 to 100 cm and horizontal distances from 2.15 to 2.85 m. The sensor rendered 1920 × 1080 at 240 fps with a 0.2 ms exposure and a rolling readout of 0.52 frame. The 90 strikes and 10 stationary controls were separate from model training, camera selection and threshold development. There were no readings on the controls.

| Test | Readings | Within limits | Mean absolute error on readings |
|---|---:|---:|---|
| Clubhead speed | 90/90 | 69/90 | 2.03 mph |
| Spin rate and axis together | 70/90 | 68/90 | 26.85 rpm and 1.74° |
| All three together | 70/90 | 52/90 | — |

All three passed on 25/45 indoor and 27/45 outdoor strikes. The experimental limits are ±3 mph for head speed, ±300 rpm and ±5° for axis tilt. Every strike counts in the pass rates, including missing readings. Head speed has a 90th percentile absolute error of 4.24 mph. Exploratory club path and attack angles have mean errors of 3.41° and 0.93° respectively. Do not use those angles for coaching.

| Earlier full-frame comparison at 2.5 m | Speed passes | Spin pairs returned | Spin pairs passing | All three passing |
|---|---:|---:|---:|---:|
| 30° / 30 cm | 29/54 | 35/54 | 34/54 | 20/54 |
| 45° / 30 cm | 37/54 | 33/54 | 33/54 | 25/54 |
| 45° / 90 cm | 41/54 | 41/54 | 39/54 | 29/54 |

These rows reuse the same 54 strikes and six stationary controls. This comparison informed the last rejection rule and the range chosen for the fresh randomized test. It does not establish an optimal pose.

**A confident rotation match can be wrong.** A first-window reading missed by 4,907 rpm on the randomized set. Requiring another consistent window and retaining the first as a check reduced the maximum reported error to 160 rpm. It cost five readings and four successful spin pairs. Repeated frames share the same optics, so agreement cannot eliminate ambiguity. The stored reports include the first window, pooled windows and final accepted readings.

## What the camera can resolve

A separate controlled experiment started from approximate ball tracks to isolate the rotation signal. All 60 new strikes were replayed at each setting. These comparisons use a single window. The simulator perturbed centers by 0.5 pixel standard deviation, diameter by up to 3% and initial angles by 1° standard deviation. This makes the comparison more optimistic than detection from a full image.

| Spin pair passes on dotted balls | 120 fps | 240 fps | 480 fps | 960 fps |
|---|---:|---:|---:|---:|
| 1080p | 16/60 | 44/60 | 58/60 | 44/60 |
| 4K | 21/60 | 51/60 | 59/60 | 50/60 |

At 45°, 30 cm high and 2.5 m away, neither the generic small logo nor stripe produced an accepted 1080p spin reading at 240 fps. The 4K stripe passed 6/60. Increasing exposure from 0.2 to 0.8 ms at 1080p and 240 fps cut dotted-ball passes from 44 to 5. The 480 and 960 fps settings are hypothetical. Seven frames span a shorter interval at higher rates. Only the spin experiment compares native resolutions. ClubNet uses a common 960 × 540 analysis grid.

## How the experiment works

- **Collision.** The generator samples club speed, path, attack, loft and face direction before computing launch. A rigid face transfers a normal impulse with variable restitution and a friction-limited tangential impulse to a uniform sphere. The center of the modeled head moves on a tilted arc. The simulator uses an approximate geometric center, centered contact and constant optical spin over the short burst. It omits shaft flex, gear effect, ball compression, turf contact and real sensor calibration. The earlier inverse swing generator remains available for the original placement study.
- **Training.** Both experiments drew on 2,200 new deliveries, equally split between indoor and outdoor environments. Driver, iron and wedge ranges are synthetic. ClubNet learns a heatmap of pre-impact center positions from intensity and motion. A regressor learns the delivery vector from the timed track and camera setup. The fitted ball launch selects the pre-impact interval in the full pipeline. Ball speed and spin are excluded from ClubNet inputs. Scoring checks for windows reaching contact.
- **SpinNet.** For candidate axes from −45° to +45°, unwrap visible ball texture into latitude bands and compare their rotation across up to seven images using circular correlation. Search 600–10,000 rpm at 100 rpm intervals. A small neural network scores the strongest matches using evidence from different frame gaps. It sees no reference spin or marking category. A 0.7 score is an experimental threshold, not a calibrated probability. Rankings come from 34,750 candidates, 686 of which met both spin limits. A fixed dot arrangement and common rendering style across splits can inflate performance.
- **Full frames.** The existing BallNet detects the resting ball and flight from reduced images. Estimated launch direction and native crops feed the spin model. The final rule requires two or more consistent votes, a majority within 250 rpm and 6°, agreement with the first window, and no strong contradiction. No readings are substituted from historical shots. Negative controls are stationary scenes. Practice swings, bad timing, unknown frame intervals, occlusions, incorrect calibration and other ball patterns still need dedicated full-frame testing.

## Reproduce

Run from the repository root with Rust. Recompute both public scorecards from the frozen predictions and labels, without weights or private recordings. The small published panels predate the current split manifest. Only the two archived names select these bundled files. New evaluation keys must pass the full camera, delivery, coverage and split checks.

```sh
mkdir -p private/motion/report
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib images::motion
cargo run --locked --manifest-path rust/lead/Cargo.toml -- motion-score --published confirm private/motion/report/results.json
cargo run --locked --manifest-path rust/lead/Cargo.toml -- motion-score --published stress private/motion/report/varied.json
```

For the private offline viewer, supply the original `confirm/` gallery with `labels.json`, per-view JPEGs, the frozen `final.json` predictions, and the corresponding `report/optics.json` comparison. Install `cwebp` and run `cargo run --locked --manifest-path rust/lead/Cargo.toml -- motion-report private/motion private/motion/report`. Keep the resulting HTML private when its inputs are private.

The historical [Rust camera and optical search](../rust/lead/src/spin_evidence/simulation/images/motion.rs) use macOS CGL for new simulated pixels. The [Rust model library](../rust/vision/src/motion.rs) uses native LibTorch. It retains the original checked burst panels and archived training, inference and marker comparison as library functions. Replaying the original detector needs an authorized frozen BallNet, ClubNet and SpinNet. The archived models remain excluded from current builds. To check the original checkpoints, set `LEAD_MOTION` to the private study root with its development windows and run `cargo test --locked --manifest-path rust/vision/Cargo.toml --lib motion:: -- --include-ignored --test-threads=1`.

For a private simulated example without a scoring key, `motion::infer::Motion::infer` uses only the camera setup and the image sequence. Input is 10–40 consecutive JPEG frames starting at 00.jpg plus setup.json containing only pose in degrees, meters and meters. This study assumes the simulator's lens, timing and aim. Club outputs are mph, path and attack in degrees. Spin outputs are rpm and signed axis tilt in degrees. Null means no read. Track coordinates use the 960 × 540 analysis grid. Spin is estimated relative to the launch frame, with positive tilt producing rightward lift.

[Fixed camera results](../examples/motion/results.json) · [Randomized results](../examples/motion/varied.json) · [Controlled optics and baseline results](../examples/motion/optics.json). Each file contains counts, mean errors, and 90th percentile errors. The optics results include a training-median baseline and raw correlation passes. Standard CI runs the physics and reporting tests. Run the optional rendering checks on macOS with `cargo test --locked --release --manifest-path rust/lead/Cargo.toml --lib -- --ignored known_rotation_from_pixels texture_and_crop`.

Next, collect synchronized physical clips with verified spin references, measured timing, different balls and independent players. Compare exposure and blur before deciding whether the printed pattern is viable. Retain misses and report coverage at each site.
