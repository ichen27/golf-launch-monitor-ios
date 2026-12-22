# Learning from rendered golf swings

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

See [training coverage](TRAINING-COVERAGE.md) for current split requirements. Published results and archives use their original generators.

[Watch five examples](../examples/tracking.mp4). The left panel is the actual 960 × 540 rear view with detections drawn after inference. The right panel shows a separate side camera for inspection and a magnified crop from the rear camera. It includes a practice swing and a failed driver reading. Slow motion holds camera frames while the side view advances between exposures. Times on the side view are relative to simulated contact or closest approach. Measurements appear after processing the burst.

For the current app detector and the six-color training recipe see [color and lighting](COLOR.md). For the later multi-angle experiment with rolling shutter, see the [camera placement study](PLACEMENT.md). The original rear-only experiment below uses its own camera and calibration.

## What drives the ball?

The renderer casts rays against a spinning sphere, an inclined swinging shaft with grip and clubhead, a tee, extra balls, a textured mat and an indoor bay or outdoor range. The driver has a rounded crown and flat face. Iron and wedge heads have different dimensions. A random camera sits 2.2–2.85 m behind the origin and 0.72–1.06 m above the ground. Three exposure samples model blur at 240 frames per simulated second. JPEG compression, grain, optical softness, pose, focal length, exposure timing and backgrounds vary.

The experiment samples a launch first. It solves backward for a compatible clubface normal using the angular impulse of a uniform sphere and estimates a club speed from a normal restitution approximation. The face meets the ball at time zero, then the club slows and the flight integrator advances the ball. A missed swing is offset and leaves the ball stationary. This is an inverse construction for training images. It cannot predict arbitrary strikes from independently commanded club motion. There are no modeled hands, shaft flex, turf deformation, gear effect, ball compression, rolling shutter or net rebound. The club type is a visual proxy based on inferred loft. No historical club label or player ID is required.

## Run the experiment

Use Python 3.13 in the virtual environment from the README and a machine with OpenGL 3.3 support. Rendering was tested on Apple M4. Linux uses EGL. FFmpeg with libx264 is needed for the replay. Allow about 1 GB for the generated clips. Start in a fresh directory for each dataset. Existing clip folders with NPZ files are rejected.

```sh
python -m pip install -r requirements-vision.txt
mkdir -p private
python -m vision.dataset private/clips --train 180 --test 80
python -m vision.field_render private/panels train 928 --full
python -m vision.field_render private/panels test 928
python -m vision.detect private/clips/train private/ball.pt --epochs 18 --coverage private/panels
python -m vision.score private/clips/test private/ball.pt private/initial.json --coverage private/panels
python -m vision.calibrate private/clips/train private/ball.pt private/correction.npz --coverage private/panels
python -m vision.dataset private/clips --benchmark --test 120
python -m vision.score private/clips/benchmark private/ball.pt private/results.json --correction private/correction.npz --coverage private/panels
python -m vision.replay private/clips/benchmark private/ball.pt private/correction.npz private/demo.mp4 0 3 10 19 24
bash ci/run.sh
```

By default, the example above uses synthetic launches and initial flight coefficients. For the mixed-data run, add `--source private/shots.csv` to both dataset commands and use the [export schema](RESEARCH.md). Use only authorized data. Add `--device mps` to the detector training command for Apple GPU training. Hardware and training may change the results. Test data should stay separate from training. Standard CI exercises the geometry and tracking logic. Two additional tests run when the graphics and training dependencies are installed.

## The boundary between images and labels

- Each NPZ clip contains compressed image bytes and sizes, camera settings, simulation metadata and labels. The alpha channel measures visibility. It is discarded from the image before compression. Ground truth provides supervision during training and reference values during scoring.
- A contrast filter proposes compact bright regions across the whole frame. A convolutional network consumes 32 × 32 RGB crops and predicts ball probability, center offsets and diameter. It has no access to club identity, launch numbers, point labels, visibility masks or scene pose.
- A geometric tracker looks for a resting detection near the calibrated mat origin in the first five frames. It links ascending detections by position, diameter and motion continuity. It requires at least five flight points. The tracker is rule-based. A robust fit estimates speed, elevation, direction, contact time and tee height from centroids and apparent diameters. A trained ridge regression corrects systematic measurement errors from the observed track.
- To run inference without labels, supply zero-padded PNG frames in time order and a camera.json with only eye and aim in meters, focal in pixels, width 960 and height 540. The launch site is the world origin with +X forward, +Y right, +Z up. Use 240 fps, at least five stationary frames and one swing per burst. Run `python -m vision.infer private/burst private/ball.pt private/correction.npz`. A null launch means no reading. Track entries are zero-based frame, image x, image y and diameter in pixels.

## What was tested

The initial run trained on 180 swings including 18 misses, comprising 4,556 images and 23,148 candidate crops. Half the clips used perturbed historical launch conditions from earlier dates. The other half used simulated launches. The newest date was held out. An 80-clip development set informed the decision to add a correction fitted on 161 training tracks. A separate benchmark then used 120 new random scenes and synthetic launches with no copied shot rows. Flight coefficients used only earlier dates. The benchmark still shares a renderer and physics model with training.

| Environment | Readings / strikes | Within all limits / strikes | False triggers / misses | Median speed error | Median elevation error | Median direction error |
|---|---:|---:|---:|---:|---:|---:|
| Indoor net | 53 / 54 | 52 / 54 | 0 / 6 | 0.40 mph | 0.11° | 0.04° |
| Outdoor range | 52 / 54 | 52 / 54 | 0 / 6 | 0.48 mph | 0.10° | 0.08° |

Limits are absolute errors of 3 mph and 1.5° per angle. Medians use returned readings. Three drivers failed to establish a resting detection. The tracker placed 1,538 of 1,613 visible post-impact centers within 3 pixels. Visibility requires at least 72% of the projected disk area. Scoring arrays use speed, elevation, direction and impact frame in that order. Changing only the calibration provided to the tracker by multiplying both camera eye and aim by 1.02 reduced the number within all limits from 104 to 86 out of 108.

The precision reflects consistent synthetic geometry, a known mat origin and fixed frame timing. It does not predict iPhone accuracy. The system has not learned to estimate spin from images. For the next test, record matched phone and launch-monitor bursts with confirmed player codes. Hold out entire locations and golfers. Include dim light, white clutter, fast drives, false triggers and failed detections.
