# SwingScope model design

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

See [training coverage](TRAINING-COVERAGE.md) for current split requirements. Published results and archives use their original generators.

The subsequent [ClubNet and SpinNet experiment](MOTION.md) tests an independent impact simulation and spinning ball textures. The original launch workflow below remains the reference for the iPhone prototype.

The first product question is whether one phone can consistently measure initial ball speed, vertical launch angle and horizontal direction. Those three numbers are the first release target. Keep a direct rear view in the experiment and weight indoor and outdoor use equally. The archived research prototype used simulated images and supplied camera calibration.

## One shot through the system

```mermaid
flowchart TD
    A[Camera setup and user target line] --> B[Calibrated geometry]
    C[Video burst] --> D[BallNet]
    D --> E[Timed ball centers and diameters]
    B --> F[Geometric launch fit]
    E --> F
    F --> G[Optional learned correction]
    F --> H[Quality checks]
    G --> H
    B --> H
    H --> I[Speed and launch angles or no reading]
    I --> J[Flight simulation]
    K[Spin with source and uncertainty] --> J
    J --> L[Estimated carry and flight]
```

### Setup and alignment

**Prototype assumption.** Camera position, lens parameters, readout timing, mat origin and target direction are supplied. The solver uses meters, with X downrange, Y right and Z up. Setup is a dependency for a real phone.

**Phone design.** Find the resting ball independently in the full preview. Estimate the ground plane and metric scale from a known reference during initial testing. Compare phone-based plane estimates against that reference. Anchor a draggable arrow at the ground point below the ball. Undistort the endpoint and intersect its viewing ray with the plane. Normalize the vector from the anchor to that intersection to set forward. A flag high above the ground is unsuitable as a ground endpoint.

Test small perturbations to the anchor, arrow, scale and phone tilt. If the resulting heading range is too wide, prompt for a longer ground reference or a different view. Clear calibration after the phone moves. The user should not need to measure a camera angle. The acceptable range remains open.

### Model 1 · Find the ball in pixels

**Implemented.** [BallNet](../rust/vision/src/ball.rs) considers [white highlights and local color contrast](COLOR.md), then processes 32 × 32 RGB patches through three convolution blocks with 12, 20 and 24 channels and a 64-unit hidden layer. It predicts ball probability, two center offsets and apparent diameter. Training combines binary classification and a Smooth L1 loss on positive locations and sizes. The existing multi-view detector was frozen for the comparison below.

**Next experiment.** Label real sequences with visible ball centers, visibility and blur endpoints. Include empty frames, spare balls, club highlights, misses and white shoes. Compare center-only detection with a version that also predicts blur length and orientation. Measure proposal recall separately. A missed proposal cannot be recovered by fine-tuning the crop classifier. Compare rendered-only, real-only and mixed training on the same untouched footage.

### Geometry · Convert a track to launch measurements

**Implemented.** [Tracking and fitting](../rust/lead/src/spin_evidence/simulation/track.rs) use a reliable stationary detection, at least five flight points and motion consistent with the resting ball. The fit projects candidate flights through the camera model and minimizes disagreement in center and diameter. It estimates impact time and tee height along with speed and angles. Sensor row timing matters. Current clips assume 240 fps. Phone capture must supply actual timestamps and report dropped frames.

**Next experiment.** Evaluate the solver with hand-marked centers and then detected centers from the same clips. If both are wrong, investigate alignment, camera timing, diameter and the motion model before retraining the detector. Test impact sound as a timing cue with a measured audio/video offset.

### Model 2 · Correct repeatable launch errors

**Implemented as an experiment.** A [small neural network](../rust/vision/src/ball/study.rs) learns the difference between the simulated launch and the geometric estimate. It receives 17 standardized features covering the nominal estimate, camera position and orientation to the ball, focal length, readout, track duration, image travel, diameter change and how much motion crosses the view. It sees no club labels, golfer identity, simulated ball coordinates or reference launch values at inference.

One hidden layer of 16 units feeds three outputs, with tanh activations and 339 trainable parameters. The correction is bounded to ±6 mph and ±1° per angle. These bounds are engineering choices, not error guarantees. The network cannot invent a reading for a rejected shot. It trains with AdamW for 80 epochs on scaled Smooth L1 loss. Geometry alone remains the default because the correction can amplify calibration errors.

### Quality and flight

**Planned.** Use track length, localization uncertainty, fit residuals, sensitivity to calibration changes and clipping at the image boundary to decide which readings to display. On a separate calibration set, measure how often readings meet the three limits within each confidence band. Report the fraction of shots accepted alongside errors. Never assign a success probability based solely on detector confidence.

**Implemented separately.** The [flight model](../rust/lead/src/launch.rs) requires initial speed, both launch angles, spin rate and spin axis. A short unmarked track has no validated spin measurement here. For research, sweep plausible spin values and show the resulting range of carry estimates. A later spin estimator needs verified reference labels. Defer club speed to a separately validated clubhead tracker. Do not use a guessed club or a fixed smash factor as a measured speed.

## First controlled comparison

The [result file](../examples/launch-study.json) records synthetic data only. The renderer created 900 new clips, 25 at each of the 36 training poses, including 90 practice swings. The frozen detector and solver returned 800 usable strike tracks for correction training. Fit and evaluation seeds were separate from the detector dataset. Each evaluation swing was replayed at five poses. The 65 cm, 37° pose was absent from both training grids.

The evaluation set consists of 90 distinct strikes and 10 practice swings. Each setting received 45 indoor and 45 outdoor strikes. A pass means speed within 3 mph and each angle within 1.5°. Rejected strikes count as failures.

| Lens and angle | Geometry passes | With learned correction |
|---|---:|---:|
| 10 cm directly behind | 41/90 | 71/90 |
| 90 cm directly behind | 78/90 | 86/90 |
| 30 cm at 45° | 89/90 | 90/90 |
| 90 cm at 60° | 90/90 | 90/90 |
| 65 cm at 37° | 90/90 | 90/90 |
| All shot views | 388/450 | 427/450 |

Both methods returned 448 readings and zero false triggers across 50 practice-swing views. Median absolute errors across readings fell from 0.73 to 0.42 mph, 0.37° to 0.08° in elevation and 0.14° to 0.09° in direction. At 90 cm and 60°, median speed error rose from 0.19 to 0.33 mph despite identical pass counts.

| Supplied camera scale | Geometry | Constant correction | Neural correction |
|---|---:|---:|---:|
| 98% | 252/450 | 301/450 | 387/450 |
| 100% | 388/450 | 397/450 | 427/450 |
| 102% | 400/450 | 378/450 | 384/450 |

The stress test scales camera position and aim together while holding pixels fixed. The constant baseline was added after inspecting the initial comparison. It adds the median residual from the training tracks to every estimate. The learned model improved the nominal result largely by helping rear views. Its performance at 102% shows why calibration must be tested before making it the default. All runs share a renderer and shot generator. None measures real phone accuracy or tests user-drawn alignment.

## Run the study

Use the [placement setup](PLACEMENT.md) and [Rust vision dependencies](../rust/vision/README.md). Allow about 4 GB for additional synthetic clips. The [original study](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/176896f90815bb9222203a8adfaeb4d6b4e931ce/docs/MODELS.md) used an authorized launch export to fit flight coefficients. Supply the same source to `Pool::read` for both splits, or use `Pool::default()` for an uncalibrated run.

Call [`lead::spin_evidence::simulation::images::library::placement`](../rust/lead/src/spin_evidence/simulation/images/library/rear.rs) with a fresh folder per split, 928 trials, two workers and the same pool. For `residual`, cross `GRID_HEIGHTS` with `GRID_ANGLES` in height-major order. For `audit`, use `AUDIT`. Collect each split separately with [`dimple_vision::ball::study::collect`](../rust/vision/src/ball/study.rs), the placement detector and two workers. Call `run_archived` with the two result sets in that order and a fresh `study.json` path.

```sh
cargo test --locked --manifest-path rust/vision/Cargo.toml --lib -- ball::study::tests::
```

The study writes study.json and study.npz in the specified folder. Supply a [PNG burst and camera.json](VISION.md) for inference. The optional launch model and the older rear-only correction are mutually exclusive. Camera settings include k1 and readout in seconds. The report uses nominal, short and long for 100%, 98% and 102% scale. Error vectors list speed, elevation and direction in that order.

## First real-world decision

Collect paired phone bursts and launch-monitor readings with a common target line. Start with directly behind and one rear diagonal, indoors and outdoors. Log camera mode, exposure, calibration, timestamps, misses, reference measurement status and opt-in golfer code for each shot. Distinguish measured values from normalized or estimated values. Sessions can contain multiple golfers. Treat historical club labels as unreliable. Reserve entire golfers and locations for final testing and keep all views of a swing together.

Compare a shared detector with fixed-view specialists given equivalent data budgets. Score speed and angle errors, misses, false triggers, setup time and failed calibration by placement. Keep a component only if it improves held-out real shots without concealing a loss of coverage. A simulated win alone does not qualify a mount or model for release.
