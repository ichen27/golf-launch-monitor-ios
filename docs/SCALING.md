# Does a bigger model improve launch accuracy?

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

See [training coverage](TRAINING-COVERAGE.md) for current split requirements. Published results and archives use their original generators.

**The 37M hybrid returned the most accurate launches on fresh synthetic shots.** Model D passed 102 of 180 regulation strikes (56.7%). BallNet alone passed 88 (48.9%). The largest transformer passed 95. The hybrid improved 16 of the baseline failures and lost two passes. Its paired 95% bootstrap interval for the improvement was 3.3 to 12.2 percentage points. These results measure one short training run per design on one simulator.

![Fresh synthetic launches, missed shots, speed error and added latency](../examples/scaling/comparison.svg)

## The size of the tradeoff

All 180 regulation strikes count. A pass requires speed within 3 mph and both launch angles within 1.5°. Errors below are means of absolute errors on returned readings, including outliers. The earlier regression set has 174 regulation strikes. The two sets have different shot and lighting mixes.

| Refiner | Fresh passes | No read | Speed (mph) | Elevation (°) | Direction (°) | Earlier passes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| BallNet alone | 88 | 39 | 6.72 | 3.08 | 3.35 | 101 |
| A · Multiscale | 95 | 42 | 4.46 | 2.57 | 3.02 | 113 |
| B · Residual | 97 | 41 | 5.12 | 2.72 | 3.07 | 109 |
| C1 · Single frame control | 99 | 41 | 5.08 | 2.67 | 3.04 | 110 |
| C · Five frames | 100 | 41 | 5.00 | 2.63 | 3.04 | 110 |
| D · Hybrid | 102 | 41 | 5.06 | 2.63 | 3.03 | 111 |
| E · 99M transformer | 90 | 41 | 5.26 | 2.80 | 3.05 | 103 |
| F · 288M transformer | 95 | 40 | 5.15 | 2.73 | 3.20 | 107 |
| Ensemble of B and C | 101 | 42 | 5.00 | 2.66 | 2.89 | 109 |
| Distilled A | 98 | 42 | 5.02 | 2.65 | 2.88 | 112 |

**Model choice.** Keep the installed detector unchanged. Take D and the 1.1M student into a paired phone study. D had one more pass than the B+C ensemble and two more than C. Those small differences do not establish a reliable winner. The student gave up four passes relative to D, with a 4.4 MB checkpoint compared with 148 MB for D. The 288M model took about 20.5 minutes to train versus 3.1 minutes for D on this machine.

**Motion.** C gained seven passes and lost six against C1. The interval for the net change ran from −3.3 to +4.4 percentage points. Repeating one frame and using five consecutive frames also tied on the earlier set. A wider search area or tracking the moving ball through the window could change the result.

**Coverage.** D missed 41 shots and returned 37 readings outside the limits. It passed 30 of 78 long exposures and 72 of 102 shorter exposures. The baseline passed 21 and 67 respectively. All models linked 43 of 50 fresh foam strikes and none of 10 controls. This small control set gives limited information about false positives.

## A solver failure that survived scaling

On fresh synthetic shot 6400288 the hybrid reported 186.2 mph for a 51.9 mph 3-iron. The six linked centers in frames 15–20 were all within 0.26 pixels of their true positions. The problem was when the track started. Impact happened at frame 6.51. The [Python solver](../vision/track.py) allowed impact at most five frames before the first linked point, so the true impact time was outside the permitted range. The fit landed on the earliest allowed time. A speed-limit check alone would have missed it.

In a **post hoc diagnostic**, allowing ten frames changed this shot to 52.3 mph. Across the same fresh set, D moved from 102 to 104 passes and 41 to 40 no-reads. Mean absolute speed error on readings fell from 5.06 to 2.01 mph. The worst speed error dropped from 134.3 to 23.3 mph. BallNet alone moved from 88 to 90 passes under the same adjustment. On the earlier set, D moved from 111 to 116 passes. These data informed the choice of ten frames. A new, independently collected test is required before adopting it. The Python default remains five frames and the iPhone solver is separate.

## Data and timing

- The [fresh shots](../examples/scaling/fresh.json) and [regression shots](../examples/scaling/regression.json) contain paired outcomes and absolute speed, elevation and direction errors for every returned regulation reading. Speed percentiles are 50th, 90th, 95th and maximum.
- The [fresh](../examples/scaling/fresh-10.json) and [regression](../examples/scaling/regression-10.json) ten-frame follow-ups keep all other settings fixed.
- [Training records](../examples/scaling/training.json) list the parameter counts, per-epoch development errors, selected checkpoints, process peak resident memory in bytes on macOS and [checkpoint hashes](../examples/scaling/SHA256SUMS). Process memory excludes some GPU allocations. Epoch times are cumulative within the fit loop and exclude data preparation and generating student targets.
- The [timing sample](../examples/scaling/benchmark.json) uses 50 warm runs after five warm-ups for one batch of 20 proposals on an M4 using PyTorch MPS. It includes input transfer and copying predictions back. It excludes the base detector, clip handling, tracking, network latency and application rendering. These are approximate timings on a shared machine. A and the student have the same architecture and their timing difference illustrates run-to-run variation.

## What changed

A frozen [BallNet](BALLNET.md) proposes balls in each frame. Every refiner gets a 32 × 32 RGB crop centered on the proposed position, the estimated diameter and the detector score. Video models also see two frames on either side, cropped at the same location. The nearest frame fills missing context at a clip boundary. Each model adjusts the center and apparent diameter by up to two pixels per component. The camera calibration, row timing, tracker and geometric fit remain fixed.

This tests how much better existing detections can be localized. A ball that BallNet never proposes stays missing. A fast ball can also leave a 32-pixel window between frames. These models do not see the whole swing, estimate spin or replace the foam conversion model.

| ID | Architecture | Parameters | Input |
| --- | --- | ---: | --- |
| A | Two convolutional branches at different scales | 1,091,251 | Center frame |
| B | Residual CNN | 8,229,027 | Center frame |
| C1 | Residual CNN, matched control | 14,013,283 | Center frame repeated five times |
| C | Same network as C1, with early temporal fusion | 14,013,283 | Five frames |
| D | Shared CNN and six transformer blocks | 36,992,099 | Five frame tokens |
| E | Linear projection per crop and ten transformer blocks | 99,329,539 | Five frame tokens |
| F | Wider projection and ten transformer blocks | 288,243,459 | Five frame tokens |
| Student | A trained on a mixture of labels and teacher predictions | 1,091,251 | Center frame |

C and C1 match initialization, example order, architecture and optimizer settings. This is the controlled temporal comparison. The other runs change both architecture and capacity. The transformer tests use one token per frame, so they test temporal attention over compact crops. They cannot establish how a pretrained, full-frame video model would perform.

## Training and evaluation

The [field renderer](../vision/field_render.py) supplied all imagery. The [published shot detector](BALLNET.md) stays frozen. The earlier field-study fine-tunes do not participate. No phone footage or paired launch monitor measurements enter this experiment.

| Split | Synthetic seed range | Purpose |
| --- | --- | --- |
| Training | 6100000–6111999 | 46,245 examples from 11,789 of 12,000 bursts |
| Development | 6112000–6112599 | 2,300 examples from 591 of 600 bursts |
| Regression | 6400000–6400239 | Earlier 240 full-frame field trials, inspected during development |
| Fresh | 6400240–6400479 | 240 additional full-frame trials reserved until after model and teacher selection |

Training samples include at most one resting and four moving detections per burst. The target must be at least 72% visible and within four pixels in center and six pixels in diameter of the proposal. These rules require simulator labels and apply only to training and development. Both full-frame tests retain every proposal and every attempt. A no-read counts against the pass rate. Foam strikes are scored only for whether a track linked. A control with a linked track counts as a false link. These pre-cut clips do not test the live trigger.

Each run uses four epochs with batch size 256, AdamW, warm-up, cosine decay and Smooth L1 loss. Initialization uses seed 721 and shuffling uses seed 812. The lowest mean development error across horizontal position, vertical position and diameter selects the checkpoint. The two best development checkpoints from B, C, D, E and F contribute equally to the ensemble. The student learns from 75% simulator target and 25% ensemble correction. All training runs use a single seed. Larger networks may need different budgets or pretraining.

The shot reports include matched gains and losses relative to BallNet. The interval comes from 10,000 paired bootstrap resamples of regulation strikes. It describes this synthetic sample, with no adjustment for comparing several architectures. Different shots from the same renderer can share systematic errors.

## Reproduce the comparison

Use Python 3.13 with the [vision dependencies](VISION.md). Use an empty study directory. The full run needs room for several gigabytes of inputs, model weights and optimizer state. The recorded run used an Apple M4 with 16 GB of unified memory. CPU execution is possible with `--device cpu` and will have different timing.

The [research release](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/tag/video-scaling-v0.1.0) contains the exact input archive and one checkpoint per model. The ensemble uses the mean of the teachers and has no additional checkpoint. Each checkpoint contains the architecture name, epoch and model state. Load trusted files with [restore](../vision/scale_train.py). All inference here runs offline.

```sh
python3.13 -m venv .venv
source .venv/bin/activate
python -m pip install -r requirements-vision.txt
mkdir -p private/scaling
gh release download video-scaling-v0.1.0 --dir private/scaling
(cd private/scaling && shasum -a 256 -c SHA256SUMS && unzip -q scaling-inputs.zip)
python -m vision.scale_study private/scaling private/replay --replay examples/scaling/training.json
```

This verifies the checkpoint hashes and repeats the two evaluations and the timing benchmark. To retrain the sequence, extract just the input archive into a separate directory. The runner resumes after completed stages, so use a new directory if the input data or training code changes.

```sh
unzip -q private/scaling/scaling-inputs.zip -d private/new-training
python -m vision.scale_study private/new-training private/retrained
```

To regenerate every input from synthetic video, start from an empty directory and use the original detector. The renderer requires OpenGL. Results can vary with graphics drivers and hardware.

```sh
mkdir -p private/render
gh release download ballnet-shots-v0.1.0 --dir private/render -p shots.pt
python -m vision.field_render private/render train 13920
python -m vision.field_render private/render test 1856
python -m vision.scale_data private/render private/render/shots.pt private/from-video train dev regression fresh
python -m vision.scale_study private/from-video private/new-results
```

To repeat the diagnostic and recreate the chart from a downloaded study, run the following after replay.

```sh
python -m vision.scale_score private/scaling fresh private/replay/fresh-10.json D --impact-lookback 10
python -m vision.scale_score private/scaling regression private/replay/regression-10.json D --impact-lookback 10
python -m vision.scale_chart private/replay
```
