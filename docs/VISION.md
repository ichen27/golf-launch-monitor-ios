# Learning from rendered golf swings

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

See [training coverage](TRAINING-COVERAGE.md) for current split requirements. Published results and archives use their original generators.

[Watch five examples](../examples/tracking.mp4). The left panel is the actual 960 × 540 rear view with detections drawn after inference. The right panel shows a separate side camera for inspection and a magnified crop from the rear camera. It includes a practice swing and a failed driver reading. Slow motion holds camera frames while the side view advances between exposures. Times on the side view are relative to simulated contact or closest approach. Measurements appear after processing the burst.

For the current app detector and the six-color training recipe see [color and lighting](COLOR.md). For the later multi-angle experiment with rolling shutter, see the [camera placement study](PLACEMENT.md). The original rear-only experiment below uses its own camera and calibration.

## What drives the ball?

The renderer casts rays against a spinning sphere, an inclined swinging shaft with grip and clubhead, a tee, extra balls, a textured mat and an indoor bay or outdoor range. The driver has a rounded crown and flat face. Iron and wedge heads have different dimensions. A random camera sits 2.2–2.85 m behind the origin and 0.72–1.06 m above the ground. Three exposure samples model blur at 240 frames per simulated second. JPEG compression, grain, optical softness, pose, focal length, exposure timing and backgrounds vary.

The experiment samples a launch first. It solves backward for a compatible clubface normal using the angular impulse of a uniform sphere and estimates a club speed from a normal restitution approximation. The face meets the ball at time zero, then the club slows and the flight integrator advances the ball. A missed swing is offset and leaves the ball stationary. This is an inverse construction for training images. It cannot predict arbitrary strikes from independently commanded club motion. There are no modeled hands, shaft flex, turf deformation, gear effect, ball compression, rolling shutter or net rebound. The club type is a visual proxy based on inferred loft. No historical club label or player ID is required.

## Reproduce the archived experiment

The [original release workflow](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/bb45c50610bfa54ae857bce4030c35ebca26aef2/docs/VISION.md) records the historical commands and parameter choices. New runs use the [Rust vision library](../rust/vision/README.md) with native LibTorch. The archived modules remain available for reproducing these controls. They do not supply the current app detector.

1. Prepare fresh folders outside the checkout. The [rear dataset](../rust/lead/src/spin_evidence/simulation/images/library/rear.rs) uses the original 180 training and 80 test clips and an independent 120-clip benchmark. A default `Pool` uses synthetic launches. For the mixed run, use `Pool::read` with an authorized [shot export](RESEARCH.md). Keep the date split fixed.
2. Generate the matched training and test coverage panels using the [archived field renderer](../rust/lead/src/spin_evidence/simulation/images/field.rs). The original example requested 928 shots per panel. The current bag protocol has different coverage requirements. Do not mix them.
3. Use [`white_archived` and `calibrate`](../rust/vision/src/ball/training.rs) with the training clips and coverage panel. The original run used 18 epochs. Use [`BallNet::rear`](../rust/vision/src/ball/score.rs) without correction on test and with the saved correction on the benchmark. Hardware and training can change the results.

The [Rust replay](../rust/vision/src/ball/historical/replay.rs) uses `dimple_vision::ball::historical::replay` with the benchmark folder, frozen checkpoint, correction NPZ, a new MP4 path and the clip indices `&[0, 3, 10, 19, 24]`. It detects the ball from the recorded synthetic rear frames. A separate OpenGL side view illustrates the known simulation around impact. Only the rear camera contributes to the estimate. The movie requires macOS OpenGL and FFmpeg with libx264.

The original rear-camera generator uses libjpeg-turbo with 4:2:0 subsampling and the accurate integer DCT. On macOS install `jpeg-turbo` with Homebrew, or set `LEAD_TURBOJPEG_LIB` to the absolute path of the shared library. The explicit `portable` value selects the Rust JPEG encoder for exploratory renders. Compression can change detections at 10 cm, so use the original codec for comparisons. Scoring saved frames does not need the encoder.

To check the [paired 10 cm replay](../rust/vision/src/ball/score/tests.rs), set `LEAD_ORIGINAL` to the private directory containing `ball.pt`, `adjust.npz`, `data/benchmark`, `verified.json` and `height_check.json`. With the Rust vision dependencies and macOS OpenGL available, run `cargo test --manifest-path rust/vision/Cargo.toml --locked --lib original_rear_height -- --ignored`. This samples five of the 120 synthetic comparisons, including indoor and outdoor shots, two practice swings and one low-camera failure.

## The boundary between images and labels

- Each NPZ clip contains compressed image bytes and sizes, camera settings, simulation metadata and labels. The alpha channel measures visibility. It is discarded from the image before compression. Ground truth provides supervision during training and reference values during scoring.
- A contrast filter proposes compact bright regions across the whole frame. A convolutional network consumes 32 × 32 RGB crops and predicts ball probability, center offsets and diameter. It has no access to club identity, launch numbers, point labels, visibility masks or scene pose.
- A geometric tracker looks for a resting detection near the calibrated mat origin in the first five frames. It links ascending detections by position, diameter and motion continuity. It requires at least five flight points. The tracker is rule-based. A robust fit estimates speed, elevation, direction, contact time and tee height from centroids and apparent diameters. A trained ridge regression corrects systematic measurement errors from the observed track.
- To run inference without labels, supply zero-padded PNG frames in time order and a camera.json with only eye and aim in meters, focal in pixels, width 960 and height 540. The launch site is the world origin with +X forward, +Y right, +Z up. Use 240 fps, at least five stationary frames and one swing per burst. Call [`BallNet::infer`](../rust/vision/src/ball.rs) with the burst directory and the rear correction loaded from the NPZ. A multiview adjustment is mutually exclusive with this correction. A null launch means no reading. Track entries are zero-based frame, image x, image y and diameter in pixels.

## What was tested

The initial run trained on 180 swings including 18 misses, comprising 4,556 images and 23,148 candidate crops. Half the clips used perturbed historical launch conditions from earlier dates. The other half used simulated launches. The newest date was held out. An 80-clip development set informed the decision to add a correction fitted on 161 training tracks. A separate benchmark then used 120 new random scenes and synthetic launches with no copied shot rows. Flight coefficients used only earlier dates. The benchmark still shares a renderer and physics model with training.

| Environment | Readings / strikes | Within all limits / strikes | False triggers / misses | Median speed error | Median elevation error | Median direction error |
|---|---:|---:|---:|---:|---:|---:|
| Indoor net | 53 / 54 | 52 / 54 | 0 / 6 | 0.40 mph | 0.11° | 0.04° |
| Outdoor range | 52 / 54 | 52 / 54 | 0 / 6 | 0.48 mph | 0.10° | 0.08° |

Limits are absolute errors of 3 mph and 1.5° per angle. Medians use returned readings. Three drivers failed to establish a resting detection. The tracker placed 1,538 of 1,613 visible post-impact centers within 3 pixels. Visibility requires at least 72% of the projected disk area. Scoring arrays use speed, elevation, direction and impact frame in that order. Changing only the calibration provided to the tracker by multiplying both camera eye and aim by 1.02 reduced the number within all limits from 104 to 86 out of 108.

The precision reflects consistent synthetic geometry, a known mat origin and fixed frame timing. It does not predict iPhone accuracy. The system has not learned to estimate spin from images. For the next test, record matched phone and launch-monitor bursts with confirmed player codes. Hold out entire locations and golfers. Include dim light, white clutter, fast drives, false triggers and failed detections.
