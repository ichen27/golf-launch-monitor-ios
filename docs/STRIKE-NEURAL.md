# Neural refinement for Strike

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

In Dimple, open **Range → Lead side → Set up camera**. For the tested configuration set the arrow right, point the rear camera 58° below horizontal and keep the long edge level and parallel to the shot. Place a white regulation ball about one third across the preview. Use 240 fps and bright light for a short exposure near 1/6000 s. [Placement and burst export](STRIKE.md) apply to this build. The original research build left Strike unscored. See [horizontal delivery](HORIZONTAL-DELIVERY.md) for the scoring paths in later builds.

In the illustrated 6-iron trial (seed 30300000), the lens was 1.54 m above the resting ball, 0.96 m across the line and 0.39 m downrange. It looked across the line at a spot ahead of the ball. The renderer varies the lens distance and offset. It models a mat, club and ball, without the golfer, other players or real-world reflections.

**CNN · Ball** and **CNN · Club** indicate accepted image refinements. A ball tap and geometric proposals still start the tracks. The neural networks do not search the entire video or recover missing proposals. Use **Asymmetric dots** only for irregular high-contrast markings. A supported optical measurement takes precedence. The independently calculated spin and its source are saved as well. No part of this experiment establishes real swing accuracy.

## How the models were chosen

- [Ball](../vision/strike_ball_ml.py) takes a 28 × 28 brightness patch and predicts presence, center and diameter. The larger of [two CNNs](../examples/strike/neural/ball-dev.json) won on localization error. It used 14,971 synthetic crops from 540 shots, a separate 64-shot calibration and a 280-clip development panel. Guarded corrections reduced mean center error from 0.239 to 0.131 pixels on eligible development patches. The launch solver keeps the original track when refinement makes the geometry unsolvable.
- [Club](../vision/strike_club_ml.py) stacks three 32 × 32 crops around a tracked leading edge. The [smaller CNN](../examples/strike/neural/club-dev.json) won on the combined development score. It checks for a head, distinguishes two synthetic shape families and corrects speed, projected face and horizontal contact. Path stayed geometric. Shape confidence cannot identify club number. The training set contained 1,450 usable tracks from 1,600 attempts. No network fills in an unseen face.
- [Optical spin](../vision/strike_optical_ml.py) checks the best rotation of observed marks against competing explanations. A linear confidence model and an eight-unit network tied on [development](../examples/strike/neural/optical-dev.json). Both returned 54 readings, 51 within 250 rpm and 6°. New geometry rules alone gave 55 and 52. The simpler learned check acts as an extra filter on new matches. There is no evidence it beats the new rules alone.
- [Speed and calculated spin](../vision/strike_delivery.py) use a separate block of 2,000 training swings after freezing the image models. A linear model and three neural sizes each ran with three initializations. The [speed comparison](../examples/strike/neural/stack-dev.json) selected 48 and 24 hidden units. For spin, each architecture predicted either rpm and angle or two spin components. A 16-unit network predicting components narrowly won on mean vector error plus 15 rpm per degree of axis error. A missing estimate costs 2,500 in that score. The representative weights use the middle-scoring seed. The 19 inputs include speed, launch angles, club speed, path, projected face, face-to-path, horizontal offset, availability flags and image evidence. The original ridge models handle unsupported outputs.
- The [Swift evaluator](../iOS/App/StrikeNetwork.swift) uses Accelerate after collecting the burst. It loads optional local weights. Missing assets, long exposures, camera placement outside the supported region or inadequate evidence can leave the earlier estimates in place. Club and delivery networks require rightward image motion at 55°–61° down. The ball refiner accepts either direction and 45°–61°. The complete system was evaluated at 58° with zero roll.

## Frozen synthetic comparison

A new confirmation split compares the original Strike fit with the full system. The core pass rule requires speed within 3 mph and both launch angles within 1.5° on one shot. A no-read counts against the pass rate. This camera has its own trial set, separate from the rear-camera benchmark.

| Panel | Attempts | Prior passes | Neural passes | Neural no-reads |
| --- | ---: | ---: | ---: | ---: |
| Regulation | 480 | 413 | 443 | 35 |
| Difficult | 120 | 82 | 87 | 30 |
| Foam, unsupported | 120 | 56 | 60 | 12 |
| Whiffs | 120 | 0 false launches | 0 false launches | 120 |

The gain was 30 passes and zero losses on the same 480 core shots. The 95% paired bootstrap interval was +4.17 to +8.54 percentage points. These intervals address variation in simulated shots only. They omit retraining and transfer to real cameras. Direction error changed from 0.202° to 0.207°, inconclusive on paired clips.

| Mean absolute error on returned readings | Prior | Neural | Neural count |
| --- | ---: | ---: | ---: |
| Ball speed | 1.04 mph | 0.50 mph | 445 |
| Elevation | 0.175° | 0.160° | 445 |
| Club speed | 1.76 mph | 1.65 mph | 430 |
| Club path | 1.47° | 1.47° | 430 |
| Projected face | 0.88° | 0.78° | 344 |
| Horizontal contact | 3.55 mm | 3.08 mm | 336 |
| Calculated spin, dots off | 599 rpm | 566 rpm | 442 |
| Calculated axis, dots off | 8.76° | 7.40° | 442 |

[With optical checking enabled](../examples/strike/neural/confirmation.json), the systems accepted 89 and 114 of 314 marked shots, with zero optical readings on 166 unmarked shots. Of the new system's 114, 107 met both the 250 rpm and 6° limits. Only two driver shots had optical spin. Simulated carry error fell from 5.33 to 4.70 yards on the 438 common projections. The 329 paired irons and wedges improved from 2.27 to 1.38 yards. Drivers remained weak at 14.72 yards on 109 pairs, with 21.1° mean axis error across the new driver's 113 returned projections. Vertical contact, attack angle and dynamic loft are unresolved.

[With optical checking off](../examples/strike/neural/calculated-only.json), paired carry error fell from 5.40 to 4.87 yards. That average includes marked balls whose printed dots still affect localization. **All 30 new launch passes came from marked balls.** Unmarked balls passed 164/166 in both versions and paired carry error worsened from 4.45 to 4.98 yards across 162 common readings. The simulation uses shared flight assumptions. Verify unmarked shots, driver curvature, no-reads and placement sensitivity with independent real measurements before scoring.

## Spin from the club approach

This second trial changes **calculated spin only**. The ball and club CNNs, launch solver, optical policy and earlier spin network stay fixed. When a supported optical rotation exists it still supplies the flight. The new estimate runs on a level 960 × 540 rightward burst at 55°–61° down, near 240 fps, with positive reported exposures no longer than 1/3500 s. A missing export or rejected output leaves the earlier policy in place.

The [new inputs](../iOS/App/StrikeApproach.swift) use three to five tracked positions just before impact. The features describe the bend of the projected club path in two directions, change and extent of the leading edge, framing, speed, tangent and offset. A mask distinguishes a missing club track from centered contact. Only launch speed, elevation and direction are available to the launch-only branch. The saved club points now include edge width in pixels. A nominal 3 ms sensor scan and a nominal arc for the tangent are modeling assumptions.

The [trial](../vision/strike_spin_trial.py) used 2,264 resolved launches out of 2,400 training shots and 455 of 480 separate development shots. It compared a static 16-unit network, linear regression with the approach features, two approach networks and two networks with auxiliary targets. Each ran from three initializations with two acceptance policies. The [selection report](../examples/strike/neural/approach-dev.json) scores mean absolute carry and lateral errors in yards plus rpm error divided by 350 and wrapped axis error divided by six. A missing projection costs 60 points. These are design choices. Selection used the lowest mean across initializations, subject to a 2% improvement and additional coverage, paired carry and axis checks. We retained the middle-scoring initialization.

The selected model has 28 inputs, 24 tanh units and six outputs. It predicts signed backspin and sidespin per unit of observed ball speed. The other four outputs trained the network to also explain simulated attack angle, dynamic loft and two impact coordinates. They are never presented as camera measurements. The selected policy accepts 250–13,000 rpm and up to 75° of tilt, compared with the earlier 500 rpm floor and 50° limit. This trial therefore evaluates the network and acceptance policy together. On the 455 development reads, the selected combination reduced carry error from 4.61 to 3.62 yd. The same architecture with the tighter policy and its own middle initialization gave 3.95 yd.

### First frozen run and failure analysis

The [first comparison](../examples/strike/neural/approach.json) at commit `1bdf768` showed lower carry error on 446 common regulation returns, from 5.38 to 4.68 yards. Difficult shots went the other way, from 4.96 to 5.92 yards on 79 pairs. Two additional low drives without prior support were off by 52 and 76 yards. The final implementation therefore allows the new estimate to refine a supported spin reading only. Those two swings retain their launch and no longer project a flight. The weights stayed frozen. We allocated a fresh replication block before scoring this policy.

In a [separate test with ball markings](../examples/strike/neural/twins.json), each of 240 shots was rendered plain and again with dots. Dots reduced the number of launch passes from 238 to 218 in both systems. The two systems saw identical pixels within each marking. On plain balls the first candidate reduced mean axis error from 8.72° to 7.47° on 235 pairs. The 95% paired interval for the change was −1.98° to −0.57°. Carry fell from 5.16 to 4.67 yards, with an interval of −1.18 to +0.20 yards. On marked balls carry fell from 4.73 to 4.28 yards on 215 pairs, also inconclusive. Optical matching was disabled throughout. These comparisons reflect this renderer's pattern and lighting.

### Fresh replication with the support check

The [replication](../examples/strike/neural/replication.json) used 840 unseen attempts at 58°. Launch and flight coverage matched shot for shot. Of 480 regulation attempts, 458 returned launches, 456 passed the launch thresholds and 455 produced flights. The new network supplied 413 approach-based estimates and 29 launch-only estimates. The earlier calculation supplied the other 13. There were 96/120 difficult passes, 58/120 unsupported foam passes and zero launches on 120 whiffs. Optical spin was off.

| Absolute error on paired regulation shots | Earlier | Final | Pairs | 95% interval for change |
| --- | ---: | ---: | ---: | ---: |
| Carry | 4.66 yd | 4.10 yd | 455 | −1.07 to −0.10 yd |
| Lateral landing | 1.735 yd | 1.389 yd | 455 | −0.52 to −0.18 yd |
| Spin rate | 567 rpm | 508 rpm | 455 | −90 to −27 rpm |
| Spin axis | 8.76° | 8.46° | 455 | −0.95° to +0.36° |
| Driver carry | 14.03 yd | 11.95 yd | 114 | −3.97 to −0.26 yd |
| Iron and wedge carry | 1.53 yd | 1.47 yd | 341 | −0.22 to +0.09 yd |
| Plain-ball carry | 4.33 yd | 4.12 yd | 152 | −1.05 to +0.65 yd |

The intervals resample simulated swings with the trained weights fixed. The 90th percentile carry error fell from 14.12 to 11.52 yd. The 85 common difficult projections improved from 6.64 to 5.02 yd, while the first run showed a loss. Driver axis error rose from 27.54° to 28.52°, while iron and wedge axis error fell from 2.48° to 1.75°. The plain-ball carry and overall axis changes are inconclusive. Very low simulated spins make the angle unstable. Unseen grip, impact height, loft and face rotation limit a single-view estimate. The replication supports testing in the unscored camera. It establishes no real-world error rate.

## Reproduce

Use Python 3.13 with the project development dependencies, OpenCV and PyTorch on a Mac with Swift. First generate `private/strike-v1/StrikeFit.json` following [the original recipe](STRIKE.md#reproduce-the-synthetic-trial). Keep optional private fallback assets identical across runs. The original experiment used a Mac mini M4, CPU training, Swift optimization and the same Dimple spin fallback for both systems. Timing is desktop processing under variable load. Checkpoint digests are in [SHA256SUMS](../examples/strike/neural/SHA256SUMS). Private weights, real video and signed builds stay outside Git.

Run from the repository root with a fresh output directory. Seed offsets 3000–4999 reserve separate downstream supervision. The inference process receives pixels, timing, camera settings and a noisy starting tap. Reference delivery and shot identity stay with the scorer.

```bash
set -e
D=private/strike-neural-run
F=private/strike-v1/StrikeFit.json
mkdir -p "$D/selected"
STRIKE_TRAINING=1 bash iOS/Tools/strike-audit.sh "$D/extract"
bash iOS/Tools/strike-audit.sh "$D/audit"
python -m vision.strike_benchmark run "$D/extract" "$D/train.jsonl" --split train --core 1600 --fit "$F" --downstream
python -m vision.strike_benchmark run "$D/extract" "$D/dev.jsonl" --split dev --core 160 --fit "$F"
python -m vision.strike_ball_ml "$D/dev.jsonl" "$D/ball"
python -m vision.strike_club_ml --train "$D/train.jsonl" --dev "$D/dev.jsonl" --out "$D/club"
python -m vision.strike_optical_ml "$D/train.jsonl" "$D/dev.jsonl" "$D/optical"
for k in ball club optical; do cp "$D/$k/$k.json" "$D/selected/"; done
python -m vision.strike_benchmark run "$D/audit" "$D/features.jsonl" --split train --offset 3000 --core 2000 --fit "$F" --networks "$D/selected" --downstream
python -m vision.strike_benchmark run "$D/audit" "$D/features-dev.jsonl" --split dev --core 160 --fit "$F" --networks "$D/selected"
python -m vision.strike_delivery "$D/features.jsonl" "$D/features-dev.jsonl" "$D/delivery"
for k in launch spin; do
  if test -f "$D/delivery/$k.json"; then cp "$D/delivery/$k.json" "$D/selected/"; fi
done
for mode in optical calculated; do
  flags=()
  if [[ "$mode" == calculated ]]; then flags+=(--no-optical); fi
  python -m vision.strike_benchmark run "$D/audit" "$D/$mode-prior.jsonl" --split confirm --core 480 --fit "$F" "${flags[@]}"
  python -m vision.strike_benchmark run "$D/audit" "$D/$mode-new.jsonl" --split confirm --core 480 --fit "$F" --networks "$D/selected" "${flags[@]}"
  python -m vision.strike_comparison "$D/$mode-prior.jsonl" "$D/$mode-new.jsonl" > "$D/$mode.json"
done
```

To include these refinements in the existing Dimple target, set `STRIKE_FIT` to the absolute path of the original fit and `STRIKE_NETWORK_DIR` to the absolute path of the selected directory at build time. The staging script removes stale exports. The original optical-on baseline used commit `2a52316`. Running the current evaluator without network exports reproduces that policy in the level simulated scenes. The secondary optical-off comparison uses the same evaluator in both arms.

### Reproduce the club approach comparison

Continue from the previous commands, keeping the first five exports in `$D/selected`. Train on offsets 5000–7399 and choose the model on development offsets 1000–1479. A trial with no qualifying candidate writes a selection report without a new model. The fresh replication disables optical matching to isolate calculated spin. The paired marking test uses one set of pixels per marking for both systems.

```bash
python -m vision.strike_benchmark run "$D/audit" "$D/approach-train.jsonl" --split train --offset 5000 --core 2400 --fit "$F" --networks "$D/selected" --downstream --no-optical
python -m vision.strike_benchmark run "$D/audit" "$D/approach-dev.jsonl" --split dev --offset 1000 --core 480 --fit "$F" --networks "$D/selected" --no-optical
python -m vision.strike_spin_trial "$D/approach-train.jsonl" "$D/approach-dev.jsonl" "$D/trial"
mkdir "$D/candidate"
cp "$D/selected/"*.json "$D/trial/approach.json" "$D/candidate/"
for system in selected candidate; do
  python -m vision.strike_benchmark run "$D/audit" "$D/$system.jsonl" --split replication --core 480 --fit "$F" --networks "$D/$system" --no-optical
done
python -m vision.strike_comparison "$D/selected.jsonl" "$D/candidate.jsonl" > "$D/replication.json"
```

The original approach and markings reports use the same exports with the earlier acceptance policy. For an exact historical replay, use the audit binary built at commit `1bdf768`, substitute `--split approach` in the loop, then run the following with that binary.

```bash
python -m vision.strike_twins run "$D/audit" "$D/twins" --fit "$F" --v2 "$D/selected" --candidate "$D/candidate" --split heldout --count 240
python -m vision.strike_twins score "$D/twins" > "$D/twins.json"
```

Set `STRIKE_NETWORK_DIR` to the absolute path of `$D/candidate` for the six-export build. Direct invocations of the audit executable also need `STRIKE_EXPOSURE_SECONDS` to supply the exposure for the approach model. The benchmark sets this automatically.
