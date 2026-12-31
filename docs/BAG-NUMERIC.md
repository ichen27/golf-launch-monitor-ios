# Predicting flight from noisy club measurements

This offline experiment asks whether a single simulated club track improves on the typical shot for the selected club. A fixed regression model estimated initial ball speed, spin rate and carry. It returned estimates for **9,409 of 12,051 view attempts (78.1%)** on the held-out simulated shots.

The camera positions here identify three noise models. The experiment uses no pixels, detector, iPhone recordings or launch-monitor measurements. It supplies the selected club and the clearance beneath the ball. It cannot establish automatic tee detection, real-world accuracy, or any change to the shipped app. The [rendered camera pipeline](VISION.md), [13-profile shared model](SHARED-IMPACT.md) and [calibrated burst benchmark](LAUNCH-BENCHMARK.md) are separate studies.

## Held-out results

Mean absolute errors below are conditional on a returned estimate. The baseline predicts each club's median training outcome. The comparison uses the exact same reads on both sides. Each attempt corresponds to one camera view of one shot.

| View | Reads / attempts | No read | Ball speed, mph | Spin, rpm | Carry, yd |
| --- | ---: | ---: | ---: | ---: | ---: |
| Behind | 3,061 / 4,017 | 956 | 4.35 | 290.72 | 9.49 |
| Trail | 3,037 / 4,017 | 980 | 4.17 | 302.89 | 8.90 |
| Lead | 3,311 / 4,017 | 706 | 4.10 | 299.51 | 8.82 |
| All views | 9,409 / 12,051 | 2,642 | 4.20 | 297.74 | 9.07 |
| Club median on those reads | 9,409 / 12,051 | 2,642 excluded | 9.47 | 480.28 | 19.86 |
| Club median on all attempts | 12,051 / 12,051 | 0 | 9.47 | 480.84 | 19.88 |

The club median can always give an answer. The model abstains when the virtual sensor supplies no club speed. Of 4,017 test shots, 59 lacked a reading in all views, 492 returned one view, 1,481 returned two and 1,985 returned all three. A single-camera user only has the selected view.

Across all tee heights combined, the regression improved the three paired errors in every one of the 117 club and camera groups. Driver had the largest carry error at 16.30 yd on 234 of 309 attempts. The 95% intervals for the reduction in paired mean absolute error were 5.07–5.46 mph, 173–192 rpm and 10.35–11.24 yd. These percentile intervals resample whole test shots 500 times, keeping camera views together. They describe this simulator's shot distribution and fitted model. They omit generator uncertainty and sensitivity to retraining.

| Clearance beneath ball, mm | Independent shots | Reads / attempts | Ball speed, mph | Spin, rpm | Carry, yd |
| --- | ---: | ---: | ---: | ---: | ---: |
| 0 | 39 | 87 / 117 | 3.10 | 307.86 | 8.84 |
| 1–15 | 585 | 1,370 / 1,755 | 4.18 | 300.91 | 9.28 |
| 16–35 | 780 | 1,806 / 2,340 | 4.32 | 300.19 | 9.15 |
| 36–60 | 975 | 2,260 / 2,925 | 4.13 | 296.24 | 8.91 |
| 61–80 | 780 | 1,851 / 2,340 | 4.15 | 292.74 | 8.92 |
| 81–102 | 858 | 2,035 / 2,574 | 4.29 | 299.22 | 9.17 |

Each exact club and clearance pair has just **one independent test shot**. Many narrow groups are too small to rank. Some favored the baseline. The model's coverage in the tall-tee bands reflects assumptions in the simulated sensor, which does not model how a tall tee changes visibility.

## Design and controls

The [generator](../course/bag_events.mjs) covers all 39 picker labels and integer clearances from 0 to 102 mm. Clearance is the gap between the ground and the bottom of the ball. A buried portion of a tee adds nothing to this distance. High tees, teed wedges and drivers played from the ground are included as stress cases. Generic wedges can share nominal geometry with loft-labeled wedges. The [head and swing assumptions](../course/engine/trainingBag.js) have no equipment-specific calibration. Each event prescribes a clean delivery, then solves impact and flight over level fairway in still air. Club–turf forces, tee breakage, whiffs, foam and measurement false positives are outside this experiment.

| Partition | Shots per club and clearance | Independent shots | Three-view rows |
| --- | ---: | ---: | ---: |
| Train | 4 | 16,068 | 48,204 |
| Development | 1 | 4,017 | 12,051 |
| Final evaluation | 1 | 4,017 | 12,051 |
| Total | 6 | 24,102 | 72,306 |

The final share was 16.67%. Separate seeds define each split. Every view follows its parent shot. The inventory audit checked seeds, event IDs and SHA-256 digests of the underlying seven delivery coordinates, independent of club, clearance or output. It found zero repeated deliveries. The final split tests new shots within the same simulated grid. The same clubs and heights appear in training.

The [numerical experiment](../rust/lead/src/venue/iron/bag.rs) reuses the shared-v2 observation simulator's assumed noise, quality, visibility and missingness. It suppresses all ball channels and inferred fields. One row contains the club, supplied gap, view and available noisy speed, path, attack, face, loft and strike offsets, with quality and uncertainty. Each prediction uses one row independently. Seeds, paired views, true contact and ball outcomes remain outside inference.

A 127-feature multi-output ridge regression with fixed penalty 12 learns residuals from the club median. Club medians, feature centers and weights use training alone. A frozen submission covers source, inputs, keys, model and inventory before either development or final inference. No development-based selection was performed. Predictions were saved before the scorer opened the corresponding target arrays.

## Reproduction

From the repository root, use Rust and Node. The portable tests validate the wire format, observations, model, paired intervals and all club, camera and clearance combinations. The optional private check reads the original **already evaluated** panel without modifying it. Use a new independent seed namespace and version for any future confirmatory study.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib venue::iron::bag
node --test course/bag_events.test.mjs
# With the original private evidence directory
LEAD_BAG_REPLAY="$HOME/private-experiments/bag-numeric-v1" \
  cargo test --locked --manifest-path rust/lead/Cargo.toml --lib venue::iron::bag::tests::archived_numeric_study -- --nocapture
```

The private output contains the protocol, inventory, observation arrays, separate keys, model, freeze record, prediction files, summary JSON and per-group CSV. Each metrics CSV contains 1,120 combinations of label, camera and height band including aggregate groups. Empty errors indicate no reads. The manifest in `sha256.json` covers 19 artifacts. Its recorded SHA-256 was `c8c216c9cd9b2baf55f75c0469979ef422709f24ff7e18b734ed31e0ee543263`. The recorded model SHA-256 was `b67b553519a26ff8733b4d77ae1c4f54f2482474935e4f3e1016d065abbeed1f`. Numerical libraries and runtime versions may affect exact bytes. Keep model weights, labels, predictions and manifests outside Git.
