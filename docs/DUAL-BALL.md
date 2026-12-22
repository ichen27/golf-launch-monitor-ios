# Ball tracking for two camera positions

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

The [paired detector](../vision/dual_ball.py) adapts DenseBall and PrecisionNet to short grayscale impact windows from two physical camera positions. Portrait shows the golfer’s trail-arm profile. The nominal lens position is 2.50 m behind the ball, 0.48 m toward the player and 0.90 m above the hitting surface. Aim downrange parallel to the target line with a 3° downward tilt. Horizontal looks downrange from about 18° off the target line. The positions change alongside the sensor orientation. A difference in shot accuracy cannot be attributed to rotation alone.

## Run a paired experiment

Use Python 3.13 with the [vision dependencies](../requirements-vision.txt), OpenGL 3.3 and Node 24. Start with a fresh private directory and the [balanced engine events](SPIN-PILOT.md). Set `WEIGHTS` to an authorized starting pair containing `dense-15.pt` and `precision.pt`. The [trajectory demo](TRAJECTORY.md#try-one-shot-without-any-training-data) supplies compatible public weights. The development comparison used the earlier [bag-v2](TRAINING-COVERAGE.md) weights recorded in the [baseline manifest](../examples/coverage/bag-v3/dev-baseline.json). The public demo uses a different pair and should produce different results.

```sh
python -m unittest discover -s tests -p 'test_dual_ball.py'
mkdir -p private
node course/engine/spin-pilot.js private/pilot
WEIGHTS=private/trajectory-demo
for mode in portrait horizontal; do
  python -m vision.dual_data private/pilot private/dual "$mode"
  python -m vision.dual_ball private/pilot private/dual "$mode" "$WEIGHTS" --count 1200 --device cpu
done
```

The modes write to separate subdirectories and can run concurrently. For Apple GPU training use `--device mps`. Preserve the event prefix, training budget and starting hashes for both candidates. The trainer requires an explicit `trailArm` station for portrait. The horizontal control accepts `rear` and previously recorded horizontal windows without a station field. A fresh directory is essential because event IDs are shared across viewpoints. The trainer refuses an existing model directory. Store the models, input recordings and labels privately.

- Each run uses the first 1,200 unique training families and adds a whiff every tenth family, starting at index zero. The resulting 1,320 windows supply 9,240 coarse patches and 6,600 refinement patches. A whiff contains a stationary ball.
- Each window contains 16 upright 464 × 192 grayscale frames. The first frame supplies the local reference. The network receives the same luminance value in each of its three color channels. The detector searches half-size frames. The refiner receives 32 × 32 crops at the original window scale. The inferred coordinates and diameters are in window pixels. Inference never reads the supervised projections.
- Training uses seed 1862, two epochs per network, batches of 128, AdamW and cosine decay. The initial learning rates are 0.00018 for DenseBall and 0.00012 for PrecisionNet. Each `models/ball/training.json` records the ordered sample digest, loss history, and starting and final checkpoint hashes. GPU training can vary across runs.
- Use [the measurement code](../vision/dual_features.py) to fit motion from candidates and [the paired study](../vision/dual_study.py) to evaluate delivery, spin and landing. No tracker in this experiment can account for a missed recording trigger. The window assumes a localized impact and a calibrated camera.

## Check for regressions on other images

Use [launch benchmark v1](LAUNCH-BENCHMARK.md) to check whether a candidate can replace both networks in the original horizontal RGB research pipeline. Keep the solver, preprocessing and shots fixed. Run the starting pair and both trained pairs before opening the development labels. With the published 400 development inputs extracted under `private/launch-dev`, run the following from the repository root.

```sh
D=private/launch-dev
for mode in baseline portrait horizontal; do
  M=private/dual/$mode/models/ball
  if [ "$mode" = baseline ]; then M="$WEIGHTS"; fi
  python -m vision.benchmark_run "$D" dev "$M/dense-15.pt" "$M/precision.pt" "private/$mode.json" --device mps
done
for mode in portrait horizontal; do
  python -m vision.benchmark_score dev examples/benchmark/dev-answers.json "private/$mode.json" --baseline private/baseline.json
done
```

This check uses full RGB frames in landscape and a regulation-ball fit even for foam. It assesses changes to the two networks under a different image distribution. Report all four panels, including missed reads and false launches. Use the paired grayscale evaluation for the comparison of camera setups. Neither simulation establishes accuracy on a new recording session.

### Development results on the 400 horizontal RGB clips

All three runs used the Mac mini GPU, identical launch-v1 development IDs and the same Python tracker and regulation solver. The first three panels show passes with no-reads in parentheses. A pass requires speed within 3 mph and both angles within 1.5°. The last column counts false launches on whiffs.

| Detector and refiner | Core, 240 | Stress, 60 | Foam, 60 | False launches, 40 |
| --- | ---: | ---: | ---: | ---: |
| Starting bag-v2 | 222 (2) | 54 (0) | 8 (0) | 0 |
| Trail-arm portrait tuning | 205 (13) | 45 (6) | 14 (1) | 0 |
| Angled horizontal tuning | 189 (27) | 42 (8) | 19 (1) | 0 |

Portrait tuning gained six core passes and lost 23 against the starting pair, a change of −7.1 percentage points (paired 95% interval −11.25 to −2.92). Horizontal tuning gained three and lost 36, a change of −13.8 points (−18.8 to −9.2). Core driver passes fell from 31/40 to 29/40 and 23/40 respectively. The 90th percentile absolute speed error among returned core readings rose from 2.01 to 2.56 and 2.44 mph. The paired intervals reflect variation in the simulated shots only.

These regressions argue against replacing the general RGB detector with either specialized pair. The 2,000-clip launch-v1 test remained reserved for this comparison. The separate paired camera experiment uses different clips and a different solver.
