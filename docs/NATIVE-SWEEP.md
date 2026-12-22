# Native 3D launch evaluation for build 122141

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

This is a field-test build. [Ball setup](LIVE-3D.md) supplies the distance
scale and ground plane. A marked direction supplies the target axis.
Neither a stable ball lock nor the number of detector hits proves that
a shot is accurate. The launch fitter can still reject the evidence.

A **pass** requires a single reading within **3 mph** of reference speed,
**1.5°** of elevation and **1.5°** of signed launch direction. Misses and
tentative fits remain in the denominator. A read can be inaccurate. For
controls, any reported launch is a failure. No historical launch regressor
fills gaps. None of the panels evaluates carry or spin.

## Historical phone footage

Offline replay used 74 paired iPhone and TrackMan events from December 20.
One Behind timestamp gap counts as a miss. The selected detector, resting
ball fit and event windows were fixed across the three setup comparisons.

| Setup used to solve the same shots | Read | Pass | No read |
| --- | ---: | ---: | ---: |
| Saved setup | 38 | 1 | 36 |
| Recompute direction from agreeing mat edges | 38 | 6 | 36 |
| Also recompute height from the ball when possible | 36 | 13 | 38 |

The last row breaks down as follows. Errors are means of absolute errors
over the reads in each row. Each read had a reference for all three values.

| Position | Attempts | Reads | Pass | No read | Speed (mph) | Elevation (°) | Direction (°) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Behind | 14 | 2 | 0 | 12 | 2.40 | 2.44 | 1.88 |
| Trail | 28 | 15 | 4 | 13 | 5.00 | 0.52 | 1.81 |
| Lead | 32 | 19 | 9 | 13 | 1.81 | 0.77 | 1.85 |
| All | 74 | 36 | 13 | 38 | 3.17 | 0.76 | 1.84 |

On the 35 shots resolved under both saved and recomputed setup, speed
error fell from 5.06 to 3.22 mph and direction error fell from 4.14° to
1.81°. Elevation error rose from 0.66° to 0.69°. Trail speed error rose from
4.34 to 5.00 mph across 15 shared reads. Two Behind reads cannot establish
reliable accuracy.

This calculation knew when each event occurred, refit the ball per clip,
used saved values where a correction was unavailable and assumed acceptance
of consistent mat edges. The historical Lead angle was outside the current
setup range. A player locks setup once per mount and confirms aim. This
diagnostic cannot measure live detection, setup completion or trigger
recall. An earlier detector's [calibration study](SIDE-CALIBRATION.md)
used a different set of resolved shots. Do not combine their denominators.

## Rendered training data and selection

The verified coupled-7i-1 scene supplied 944 setups, each rendered from
Behind, Trail and Lead on four NVIDIA L40 GPUs. The 2,832 retained clips
cover 13 clubs and 52 related right-handed motion variants on **one rig**.
Bay contributed 708 clips, Home 648, Fairway 744 and Range 732. Lighting
covered bright (564), day (567), dim (570), dark (567) and twilight (564).
Exposure spanned 0.25–3.5 ms. Readout, sensor noise, clothing and clutter
varied. The 2,520 moving and 312 stationary windows contain 27 frames of
960 × 540 unmarked luma at 240 Hz. They cover early departure through
100 ms after contact. Long outdoor flight and indoor rebounds after that
window cannot be evaluated here.

The archive retained source manifests and packed training features for
236 complete batches, review proxies, and selected raw samples. The first
48 raw bursts produced 62,628 matching ordered candidates across Swift and
the portable packer. Review encodes never supplied training pixels. See
[training and provenance](NATIVE-DETECTOR.md) for the packer and split.

The baseline used optical patches and the earlier 48 rendered bursts.
This sweep added 2,091 eligible clips. The remaining 741 use related
motions ending in `_3` and supplied no training examples. The largest
balanced fit used 210,330 proposal rows, including 66,568 positives.
The selected checkpoint, named `cp-0004`, added only 81 eligible clips
from the first 120 and 2,916 rows. Seeds were fixed, including forest
random state 412. Training ran on an Apple M4. No phone video or launch
monitor labels entered the training set.

The candidates below used one Swift detector implementation and solver.
The development set had 192 moving cases per position. All ten produced
zero launches on the same 144 stationary controls.

| Fit | Behind pass | Trail pass | Lead pass | Pass / 576 | Read / 576 |
| --- | ---: | ---: | ---: | ---: | ---: |
| Baseline | 157 | 124 | 79 | 360 | 370 |
| **Selected early** | 155 | 127 | 80 | **362** | 373 |
| Fast early | 156 | 120 | 82 | 358 | 366 |
| Intermediate 0032 | 155 | 121 | 81 | 357 | 370 |
| Intermediate 0128 | 155 | 119 | 86 | 360 | 373 |
| Fast 0128 | 152 | 116 | 84 | 352 | 367 |
| Final capped | 151 | 115 | 85 | 351 | 366 |
| Final fast | 150 | 116 | 82 | 348 | 364 |
| Balanced early | 148 | 116 | 83 | 347 | 362 |
| Final balanced | 152 | 118 | 84 | 354 | 368 |

Two additional passes on a selection panel are weak evidence. The larger
fits sometimes improved Lead but lost ground elsewhere. Repeated seeds and
independent golfers are missing.

## Additional synthetic checks

| Input | Behind reads / passes | Trail reads / passes | Lead reads / passes | All reads / passes | False launches |
| --- | ---: | ---: | ---: | ---: | ---: |
| Separate optical set, 160 moving per position | 124 / 116 | 87 / 83 | 74 / 70 | 285 / 269 of 480 | 0 of 120 |
| Related Omniverse motions, 213 moving per position | 104 / 101 | 121 / 111 | 70 / 59 | 295 / 271 of 639 | 0 of 102 |

The second line used lossy H.264 review copies after selection, with known
camera, rest, aim, contact clock and row timing. It measures a related rig
under compression. The dark subset passed 42/153 versus 68/129 by day.
Home passed 25/141 versus 87/165 on Fairway. These subsets differ in more
than one variable. The data do not establish a causal lighting effect.

## Standard launch benchmark v1

This is a [system comparison](LAUNCH-BENCHMARK.md) against the starting
native detector. Both runs use the same calibrated inputs, detector code,
linker, 3D geometry and rejection rules. Training data differ. The choice
was frozen on the separate optical development set before scoring v1.
Neither v1 split supplied training or model selection data in this round.

The benchmark tests a calibrated burst near the rear view. The camera,
resting location, diameter, tee gap and row timing are supplied. The
detector sees distorted 960 × 540 grayscale frames and estimates the path.
Frame eight is the fixed search origin within the public pre-roll range.
Impact, launch and whether a strike occurred are withheld. Observations
use row timing in the sensor image before the supplied radial correction.
The solver rejects tentative, backward and downward launches. The foam
panel uses the regulation solver's fixed 42.67 mm diameter as a diagnostic.
It cannot validate live foam scoring.

The runner streams the release ZIPs, checks the locked manifest and each
entry hash, and requires the exact expected membership. It refuses an
existing output directory. Each run records the detector, solver, adapter,
weights and input hashes and then hashes both submissions. The Mac replay
tool now drains temporary camera buffers for each burst. After that change
both development submissions were byte-identical to the original files.

Use the [native build and fit commands](NATIVE-DETECTOR.md) and install
[the vision dependencies](../requirements-vision.txt). Keep the original
input archives and matching JSON manifest together under each split.
Run inference in a directory without the private evaluator answers.

```bash
for split in dev test; do
  python -m vision.native_benchmark "$split" "$inputs/$split" \
    "$run/detector" "$run/geometry" "$run/base/FlightDetector.json" \
    "$run/selected/FlightDetector.json" "$run/v1-$split"
done
```

Verify the hashes in each `freeze.json` before supplying the frozen
submissions to the evaluator. Run the following in the scoring environment.

```bash
python -m vision.benchmark_score dev examples/benchmark/dev-answers.json \
  "$run/v1-dev/selected.json" --baseline "$run/v1-dev/baseline.json"
python -m vision.benchmark_score test "$key" "$run/v1-test/selected.json" \
  --baseline "$run/v1-test/baseline.json"
```

| Recorded artifact | SHA-256 |
| --- | --- |
| Baseline detector weights | `c43dabc1506f9cf55a5ab0c2d937967a05dfd5d9c92efc7f1789adc29ec461dc` |
| Build 122141 weights | `12e11576de9be45d48534810a46be0e24cc009d2d90b6470d8d7cc418eb0589f` |
| Mac bridge | `d0d815572abdf6d776a46decc8d7601cd33bed58805004f8e342ab82326668b8` |
| Solver | `0c27f8b5405a6f974c078e3512e52f90c6505ca0841181c3ed358490cf3bf136` |
| Baseline submission on test | `fb70310c6c6ba24744c5ab2bc7ae0f27a22bb8e9e71d10b37cb4e69aabd0a716` |
| Selected submission on test | `7f12b4bdf9ff80aa26ab68a4fd7c729af47621096375135835966254a6733257` |

In the first three panels success means all three measurements passed.
In controls, success means a whiff with no false launch. The interval
is the paired 95% change in success in percentage points, using 10,000
draws within the benchmark's shot and environment groups.

| Split | Panel | Total | Baseline successes | Selected successes | No read | Wrong read | Gains / losses | Change (95% interval), pp |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| dev | core | 240 | 99 | 98 | 133 | 9 | 5 / 6 | -0.42 (-2.92 to +2.08) |
| dev | stress | 60 | 12 | 13 | 46 | 1 | 2 / 1 | +1.67 (-3.33 to +6.67) |
| dev | foam | 60 | 6 | 5 | 37 | 18 | 0 / 1 | -1.67 (-5.00 to +0.00) |
| dev | control | 40 | 40 | 40 | 40 | 0 | 0 / 0 | +0.00 (+0.00 to +0.00) |
| test | core | 1,200 | 456 | 473 | 688 | 39 | 38 / 21 | +1.42 (+0.17 to +2.67) |
| test | stress | 300 | 61 | 59 | 237 | 4 | 3 / 5 | -0.67 (-2.67 to +1.00) |
| test | foam | 300 | 30 | 29 | 177 | 94 | 3 / 4 | -0.33 (-2.00 to +1.33) |
| test | control | 200 | 200 | 200 | 200 | 0 | 0 / 0 | +0.00 (+0.00 to +0.00) |

Absolute errors for the selected model on held-out readings only, in
the order **speed (mph) / elevation (°) / direction (°)**. The maximum
in each column can come from a different shot.

| Panel | Readings | Mean | 90th percentile | Maximum |
| --- | ---: | --- | --- | --- |
| core | 512 | 1.09 / 0.40 / 0.12 | 2.64 / 0.73 / 0.27 | 9.10 / 2.75 / 1.30 |
| stress | 63 | 0.61 / 0.26 / 0.25 | 1.65 / 0.50 / 0.67 | 4.61 / 1.95 / 1.24 |
| foam | 123 | 2.52 / 2.19 / 0.70 | 5.15 / 4.07 / 1.53 | 9.95 / 5.44 / 2.66 |

Coverage on the core regulation panel varies with the simulated shot and setting.
These slices overlap.

| Core subset | Attempts | Pass | No read | Wrong read |
| --- | ---: | ---: | ---: | ---: |
| stratum driver | 200 | 53 | 139 | 8 |
| stratum long-iron | 200 | 73 | 115 | 12 |
| stratum partial | 200 | 69 | 129 | 2 |
| stratum short-iron | 200 | 97 | 101 | 2 |
| stratum wedge | 200 | 106 | 91 | 3 |
| stratum wood-hybrid | 200 | 75 | 113 | 12 |
| environment indoor | 600 | 156 | 436 | 8 |
| environment outdoor | 600 | 317 | 252 | 31 |
| exposure long | 400 | 69 | 324 | 7 |
| exposure short | 800 | 404 | 364 | 32 |
| lighting bright | 204 | 76 | 119 | 9 |
| lighting cool | 193 | 84 | 104 | 5 |
| lighting day | 207 | 83 | 119 | 5 |
| lighting dim | 210 | 79 | 125 | 6 |
| lighting shade | 204 | 70 | 125 | 9 |
| lighting warm | 182 | 81 | 96 | 5 |
| view 0-15 | 960 | 364 | 559 | 37 |
| view 16-45 | 240 | 109 | 129 | 2 |

The core rate rose from 38.00% to 39.42%. The paired interval excludes zero
for this simulated shot mix. It omits training variation and the domain gap
to phones. Stress and foam results went in the opposite direction with
intervals spanning zero. The change does not justify a general accuracy
claim. On the core panel, 688 missing readings cost far more passes than
the 39 inaccurate readings. Indoor exposure over 1.35 ms deserves particular
attention. Check shutter duration, image contrast and usable frames after
impact during the [field session](LIVE-3D.md).

### Timing and repeatability

Each fit replayed all 400 development clips separately on an Apple M4.
Timing includes loading the in-memory NPZ, JPEG decode, camera setup, luma
conversion, one resident Swift detector, per-clip solver process startup
and the returned estimate. It excludes ZIP extraction, model startup,
scoring and UI. Each pass reproduced every saved development prediction.
Peak resident sizes are separate high-water marks for the Python process
and largest child. They do not represent simultaneous use.

| Detector | Median (ms) | 95th percentile (ms) | Python peak (MiB) | Child peak (MiB) | First / last 100 median (ms) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Baseline | 63.5 | 90.9 | 482 | 79 | 64.9 / 63.6 |
| Selected | 62.9 | 87.7 | 458 | 58 | 63.2 / 63.1 |

The final block did not slow down on the Mac. Device memory, latency and
sustained thermal performance remain unmeasured. The final setup-only
changes affect switching ball types and the progress ring. The benchmark
does not execute the setup interface.
