# Dimple measurement standard v1

**One attempt per swing or control. One source per value. One frozen comparison per claim.** Use this standard for new ball, club, contact and spin experiments. It covers collection, training, evaluation and review. The [launch benchmark](LAUNCH-BENCHMARK.md) remains authoritative for post-shot launch. Existing model weights, gameplay gates and published results retain their original meaning.

Start with the [run card](../examples/measurement/RUN.md). Check the [split inventory](MEASUREMENT-SPLITS.md) before fitting. Use the [scorecard](MEASUREMENT-SCORE.md) on the frozen returns. Keep videos, reference keys, manifests with private IDs, trained private weights and per-shot results outside Git.

## 1. What to record

Start the log **before** arming. Assign a stable event ID, a family ID for related events and one row per intended view. Log strikes, whiffs, practice swings, setup motion, clutter and spontaneous captures. Include missing clips, failed fits and missing monitor readings. Keep control type and total monitored idle time for false triggers per hour. A saved shot list alone cannot recover the denominator.

| Level | Required information | Check |
| --- | --- | --- |
| Visit | Pseudonymous participant, venue, session, local day, device, OS, build, model hashes, camera mount, lens, measured aim and height, handedness, club selection, actual ball and markings | Preserve calibration and clock alignment. Keep names separate. |
| Attempt | Event, family, view, scene, setup changes, independent outcome, trigger, capture ID, reference ID, window times and failure reason at each stage | Match by synchronized time and unique IDs. Record ambiguous or flagged pairs. Never pair by club or position in a list alone. |
| Frame | Sensor timestamp, frame dimensions, orientation, exposure, readout, dropped frames, ball center and diameter, visible club landmarks or silhouette, confidence, rejection and track membership | Use original image pixels from top left, x right and y down. Save crop transforms, observed versus interpolated points, occlusions and impact time with uncertainty. |
| Result | Per-field value, source, estimator revision, raw or gated status, uncertainty where available, fallback and rejection reason | Keep camera, stored comparison, later candidate, normalized flight and actual game decision distinct. |

This is the collection target. Current exports cover a subset. Mark missing metadata unknown. A confidence score or a predicted absolute error needs calibration on independent labels before it can describe probability.

### Common physical quantities

Use the **struck ball's initial state** and delivered club state in a measured target frame. For the current right-handed convention, positive horizontal angles point right of target, vertical angles point up and positive spin tilt curves right. Document handedness and validate any coordinate conversion with signed examples. Target alignment error is a separate measurement. Never subtract the mean error of the test session.

| Quantity | Canonical keys and units | Label and evidence |
| --- | --- | --- |
| Ball launch | `ball_mph`, `elevation_deg`, `direction_deg` | Fit timestamped airborne observations with camera calibration. Compare with raw synchronized launch on that ball. |
| Club delivery | `club_mph`, `path_deg`, `attack_deg`, `face_deg`, `loft_deg` | Head speed, path, attack angle, face angle to target and dynamic loft at impact. Use delivered center-face values. Record the reference instrument's definition. Keep requested swing settings and the local normal on a curved face separate. |
| Face contact | `lateral_mm`, `height_mm` | Face-center origin, positive toe and high. Use registered face marks or compatible independent impact labels with known origin and scale. Record reference quality and uncertainty. Never fill missing contact with center. |
| Spin | `spin_rpm`, `axis_deg` | Total rate and signed axis. Distinguish observed rotation of visible markings from a prediction using other quantities. Keep monitor-estimated spin separate from independently measured spin. |
| Derived | `face_to_path_deg`, `smash` | Wrapped face minus path, ball speed divided by positive club speed. Compute for each side on the same event when both inputs exist. |
| Flight | Carry and signed offline at first landing in yards, rollout separately | Use the [field study](FIELD-STUDY.md). Separate actual landing, modeled flight, reference substitutions, foam-to-regulation conversion and game terrain. Flight is outside the detection score. |

## 2. How to track

Keep detections, association across frames, calibration, motion fit, learned corrections and physics distinguishable in the run card. Save intermediate evidence for the field being estimated. An image-supported head track can inform a learned strike estimate even if the moment of contact is occluded. It does not prove that contact was seen.

| View | Evidence rule |
| --- | --- |
| Behind | Require positive club visibility and no launch fallback for image-supported delivery. Zero visible frames or a launch-only fallback means inferred. Missing visibility proof means unknown. |
| Standard Trail | Check speed independently. Require the path and attack quality checks together for those angles. Track each contact axis separately as an estimate from silhouette motion and head geometry. Keep raw returns when gate information is missing. |
| Lead | Use supported ball motion and club speed/path. Keep projected leading-edge angle and offset separate from physical face angle and toe offset. |
| Close Trail | Use its own calibration and the per-output motion mask. Treat launch-only branches and attack as inferred. Preserve separate evidence for spin rate and axis. |

The scoring vocabulary is `image` for a field backed by relevant tracked motion, `optical` for observed rotation, `inferred` for a fallback or model without that evidence, `projected` for screen geometry and `unknown` for unverifiable support. A missing field is absent. Keep method and source distinct. A network can refine an observed track, and a numerical solver can infer an unobserved value. [Camera-specific implementations](../iOS/App/SharedImpactCapture.swift) and [model inventory](../vision/models/README.md) explain the adapters.

## 3. What to train on

| Task | Eligible examples and labels | Keep separate |
| --- | --- | --- |
| Ball detection and tracking | [bag-v3](TRAINING-COVERAGE.md) balanced across 29 clubs and 15 shot types, regulation and foam, plus controls. The minimum full detector block has 928 clips including 58 controls. Train visibility, center and diameter on visible frames. Add verified phone annotations from training groups. | A stationary visible ball is positive for localization and negative for launch. Mask occluded or unlabelled pixels. Use hard negatives from training only. |
| Trigger, club motion and contact | Time-labelled video with visible head, shaft or face features, frame timing, independent delivery and registered strike locations. Retain negative motion and partial labels. [Rendered engine video](ENGINE-VIDEO.md) supplies controlled labels. | A projection or a launch-derived club guess cannot supervise physical contact as ground truth. Evaluate ability to find the window separately from an aligned crop. |
| Delivery and spin reconstruction | [Shared impact](SHARED-IMPACT.md) uses simulated measurement vectors, uncertainty and availability. Keep its 13-profile scope explicit. Train downstream stages on disjoint or out-of-fold upstream predictions. Use verified marked-ball rotations for the optical branch. | Numerical vectors cannot test pixel detection. The [Close study](TRAIL-IMPACT.md) covers Driver and 7 iron. The [paired camera replay](PAIRED-CAMERAS.md) is development only. |

All pretraining, supplements, calibration, augmentation, distillation and threshold selection count toward data exposure. Split **before** deriving samples. Keep every view, crop, replay, alternative collision law, rerender and matched control from a family together. Keep capture days and sessions intact. Use disjoint players and venues for independent field testing. Reserve launch-v1 dev and test seed ranges. Run the [combined inventory check](MEASUREMENT-SPLITS.md) and retain the manifest hash, actual source counts, sampling weights, exclusions and label masks. Missing provenance limits a run to diagnostics.

Use training for fitting, development for selection and the sealed test for a frozen comparison. Keep the [previously inspected 18-attempt visit](PORTRAIT-MOTION-PREDICTION.md) in development. The production locator used all 17 available clips. A historical split called test that informed a revision is a regression set for that revision. Use fresh reserved data for confirmation.

## 4. How to decide

1. **Freeze the question.** Pick the baseline, supported views, primary metric, minimum useful gain, maximum acceptable regressions and resource budget before evaluating. For a detector-only comparison hold training examples, budget, calibration, windows, tracker, fit, fallback and gates fixed. Label changes to that pipeline as a system comparison. Report seed-to-seed variation and the cost of pretraining.
2. **Find the failing stage.** On independently labelled frames report precision and recall using a declared matching radius, center and diameter errors in pixels, club landmark error, track gaps, visible frames and impact timing error in frames and ms. Measure trigger recall and false triggers separately. A preselected burst cannot establish capture reliability.
3. **Score all attempts.** Report coverage, missing labels, paired bias, mean and 95th percentile absolute error with units and sample sizes, plus source breakdowns and joint successes. Show both all-return and evidence-supported results. Compare with launch-only delivery, constant center contact and the current camera estimate on the same attempts. Show common-read errors alongside gained and lost reads. Stratify by camera, ball, club, scene, lighting and shot type. Review the largest failures and calibration by confidence.
4. **Use the right panel.** Run all four [locked launch panels](LAUNCH-BENCHMARK.md) for compatible launch systems. Use matched development renders to debug views. Score numeric, rendered, captured clip replay and consecutive live attempts separately. Publish paired 95% intervals using the benchmark procedure for v1 and independent clusters for new studies, keeping families or repeated players together. State the independent group count. With too few groups or a gain interval crossing zero, report an inconclusive result.
5. **Check on device.** Verify exported-model parity, model size, peak memory, median and p95 latency, dropped frames and sustained thermal behavior on the same phone. Prefer the smaller deployable candidate when the gain is inconclusive. Before promotion, run the [field checklist](CAMERA-FIELD-CHECK.md) on fresh synchronized attempts. Freeze release thresholds before opening labels. These research diagnostics grant no gameplay or scoring changes.
