# SwingScope experiments and downloads

This index covers the December 2026 prototype. Start with the [four-camera replay](../examples/placement.mp4) or download the [interactive placement report](../examples/placement.html). GitHub displays HTML as source. Download each HTML file with the raw download button and open it locally. All three reports run offline.

**What the evidence supports.** A diagonal rear view makes launch easier to measure in the simulator. Optical spin can work when surface detail survives the exposure. The foam conversion depends heavily on rebound. No study here establishes accuracy on a physical phone or measured outdoor landings.

[Pebble Beach simulator](../examples/pebble/index.html) · [Course data, sample shot and limits](PEBBLE.md) · [Seventh tee preview](../examples/pebble/preview.jpg)

**[Launch benchmark v1](LAUNCH-BENCHMARK.md)** · Compare models on the same 400 development and 2,000 held-out synthetic clips. Score regulation launches, difficult shots, foam and false launches separately.

**[Temporal launch models](TEMPORAL.md)** · Compare 22 trained checkpoints across six architectures, two seeds and up to 96,000 synthetic training clips. [Download weights and predictions](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/tag/temporal-launch-v1)

## 1 · Camera placement

![Launch passes for each camera height and angle, with a separate confirmation set](../examples/analytics/placement.svg)

The first 36 positions reused 54 strikes and six stationary controls. Seven positions then saw 126 new strikes and 14 controls. At 45° the 30 cm lens passed 125 of 126. At 90 cm it passed all 126, but ignoring sensor row timing cut that to 37. Hardware timing deserves a test before choosing a mount.

| Question | View | Data and method |
| --- | --- | --- |
| Why does height matter directly behind the ball? | [Same drive at 10 and 90 cm](../examples/placement/heights.png) | [Paired trial errors](../examples/analytics/trials/rear-height.json) · [Original tracker](VISION.md) |
| How does the ball tracker handle missed shots? | [Rear and side video](../examples/tracking.mp4) | [120 clips with tracks and scores](../examples/analytics/trials/rear-tracking.json) |
| Which placements worked indoors and outdoors? | [Interactive grid](../examples/placement.html) · [Synchronized video](../examples/placement.mp4) | [Grid](../examples/placement/grid.summary.json) · [Confirmation](../examples/placement/confirm.summary.json) · [Stress tests](../examples/placement/stress.json) · [Method](PLACEMENT.md) |
| Did learned correction improve launch? | [Design and analysis](MODELS.md) | [500 trial views](../examples/analytics/trials/launch.json) · [Results by scale and pose](../examples/launch-study.json) |

The first rear-only tracker passed 104 of 108 strikes at the original 72–106 cm lens heights and 65 at 10 cm. It returned 105 and 99 readings respectively, with no false triggers on 12 controls. This early test moved a frozen system outside its training range. The later grid trained across positions and changed the camera model. Compare heights within each study.

For trial-level checks, [grid](../examples/analytics/trials/placement-grid.json) and [confirmation](../examples/analytics/trials/placement-confirm.json) store one record per synthetic view. Group by seed to avoid counting views as independent swings. Launch arrays give mph, elevation and signed direction in degrees, then contact frame where present. Track points give frame number, center x and y, and apparent diameter in pixels. The launch audit contains the raw fit and correction inputs at nominal, 98% and 102% scale.

## 2 · Clubhead and spin

![Pass rates for simulated marker layouts and a separate full-frame study](../examples/analytics/spin.svg)

[Interactive impact replay](../examples/motion/index.html) · [Optics comparison](../examples/motion/optics.json) · [Matched cameras](../examples/motion/results.json) · [Varied poses](../examples/motion/varied.json) · [Methods and failure cases](MOTION.md)

The [marker experiment](../examples/motion/markers.json) uses a separate seven-frame window with approximate centers and launch angles. Each pattern sees the same 120 deliveries, half indoors, at 45°, 90 cm height and 2.5 m distance. Exposure is 0.2 ms. The simulated hand-drawn designs use 12 irregular layouts per condition. A score below 0.7 gives no reading. Null entries retain those attempts. The arrays store absolute rpm and axis errors in delivery order, starting at seed 1230100.

| Pattern | Earlier exploratory passes / 120 | Archived rerun passes / 120 |
| --- | ---: | ---: |
| Printed reference | 80 | 80 |
| 34 dots, 6–9 mm | 75 | 76 |
| 24 dots, 6–9 mm | 77 | 69 |
| 12 dots, 6–9 mm | 41 | 45 |
| 34 dots, 4–5 mm | 20 | 18 |
| 34 dots, 1–2 mm | 0 | 0 |

Only aggregate counts survived the earlier exploratory comparison. The rerun reconstructs the layouts with [a saved generator](../vision/markers.py). The exact source of the difference is unresolved. The ranking of 24 versus 34 large dots reversed. The runs share deliveries, so pooling them would inflate sample size. Treat both patterns as candidates for testing on real balls.

**Automatic spin.** In the separate [fallback analysis](../examples/analytics/fallback.json), 68 of 70 optical readings met both limits. None of the remaining 20 estimated readings met both. Their mean absolute errors were 845 rpm and 7.44°. The fallback receives harder cases and used historical launch data. This exploratory analysis predates the app's range checks. Ten stationary controls produced no readings. Keep estimates labeled and avoid relying on estimated curvature.

Re-score the saved full-frame trials without the detector. The reference labels remain separate from the predictions. The [automated checks](../tests/test_analytics.py) compare both scorecards with the published JSON.

```sh
mkdir -p private
for split in confirm stress
do
  base="examples/analytics/trials/motion-$split"
  python -m vision.motion_score "$base-labels.json" "$base-predictions.json" "private/$split.json"
done
```

## 3 · Flight and foam conversion

![Mean absolute carry errors for normalized regulation launches and simulated foam conversion](../examples/analytics/carry.svg)

[Flight chart](../examples/flight.html) · [Example shot](../examples/shot.json) · [240 Hz trajectory CSV](../examples/trajectory.csv) · [Pooled errors](../examples/analytics/flight.json) · [Numerical camera tests](../examples/analytics/camera.json) · [Methods](RESEARCH.md)

The regulation study held out each of six date groups in turn. The 274 screened records contain multiple players and unreliable club labels. Neither player nor selected club was a model input. With recorded spin, fitted carry agreed with normalized launch-monitor output to 1.65 yd mean absolute error. Estimating spin raised this to 6.68 yd. The reference is another trajectory calculation.

The earlier numerical rear camera used 115 held-out launches and 32 timing and noise draws per launch. At 0.5 px noise and the nominal pose, the wider training distribution passed 2,082 of 3,680 draws with seven frames and 2,581 with 18. Repeated draws describe sensitivity. They are not additional independent shots.

[Foam at Home](FOAM.md) · [Model and stress results](../examples/motion/foam.json) · [Projected flight](../examples/ios/foam-flight.png)

The paired model estimates a regulation shot from a foam launch. Doubling the typical carry error by increasing simulated rebound illustrates why measuring real foam properties matters. The two foam clips test the complete video path on one delivery with and without dots. The 4,000 evaluation pairs test the conversion separately using noisy inputs.

## 4 · App and validation

[Validation results by test](VALIDATION.md) · [Build and replay](../iOS/README.md) · [Six synthetic clips and setup files](../iOS/Fixtures) · [Alignment](../examples/ios/setup.png) · [Tracking](../examples/ios/track.png) · [Launch](../examples/ios/estimate.png) · [Estimated spin](../examples/ios/automatic-spin.png)

| Check | Scope |
| --- | --- |
| [Python tests](../tests) and [hosted workflow](../.github/workflows/checks.yml) | Flight math, fits, rendering, motion, transfer, benchmark counts, charts and local links. The minimal environment skips optional graphics and training tests. |
| [Native tests](../iOS/Tests/FlightTests.swift) | Launch, motion, storage, spin routing, video replays and flight parity. Model-dependent assertions run when local weights are present. |
| [UI tests](../iOS/UITests/RecorderTests.swift) | Align, replay, inspect frames, switch balls, view flight, save and reopen shots. |

Run these commands from the repository root in the [project environment](../README.md). For full coverage install the [vision dependencies](../requirements-vision.txt), use a working OpenGL context and install Node.js. Run the native suites separately with the [Xcode instructions](../iOS/README.md).

```sh
bash ci/run.sh
python charts.py
git diff --exit-code -- examples/analytics
```

To rerun the additional experiments after [rear training](VISION.md) and [motion training](MOTION.md), use the following paths. The aggregate export expects the outputs from evaluate.py and camera.py in the locations shown in the main README.

```sh
python -m vision.rear_height private/clips/benchmark private/ball.pt private/correction.npz private/results.json private/height.json
python -m vision.markers private/motion/spin.pt private/markers.json
python analytics_export.py private private/shots.csv private/aggregates
```

Personal shot rows, date-level records, recordings, fitted models and local app packages remain private. This repository includes the editable simulations, representative rendered clips, standalone reports, synthetic evaluation tracks and aggregate statistics. Large intermediate training frames can be regenerated using the linked methods. A clean app checkout supports collection and replay without private weights.
