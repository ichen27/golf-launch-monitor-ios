# Ball tracking for two camera positions

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

The [paired detector](../rust/vision/src/detector.rs) adapts DenseBall and PrecisionNet to short grayscale impact windows from two physical camera positions. Portrait shows the golfer’s trail-arm profile. The nominal lens position is 2.50 m behind the ball, 0.48 m toward the player and 0.90 m above the hitting surface. Aim downrange parallel to the target line with a 3° downward tilt. Horizontal looks downrange from about 18° off the target line. The positions change alongside the sensor orientation. A difference in shot accuracy cannot be attributed to rotation alone.

## Run a paired experiment

Use the [Rust vision setup](../rust/vision/README.md), Node and a Mac with OpenGL for the legacy renderer. Start with a new private folder and the same authorized source weights for both arms.

```sh
cargo test --locked --manifest-path rust/vision/Cargo.toml --lib -- samples:: detector:: --test-threads=1
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib spin_evidence::dual::
```

Use the [shared event renderer](../rust/lead/src/spin_evidence/dual/data.rs) to materialize the two modes in separate subdirectories. The [Rust fit](../rust/vision/src/training.rs) takes the pilot, experiment root, mode, starting weights, count and device. Pass `portrait` and `horizontal` separately with 1,200 families. Use CPU or MPS as appropriate. For the full provenance see the [pinned initial recipe](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/cec19469e8f970729d14cfdd648ba89f1b41f364/docs/DUAL-BALL.md).

- Each run uses the first 1,200 unique training families and adds a whiff every tenth family, starting at index zero. The resulting 1,320 windows supply 9,240 coarse patches and 6,600 refinement patches. A whiff contains a stationary ball.
- Each window contains 16 upright 464 × 192 grayscale frames. The first frame supplies the local reference. The network receives the same luminance value in each of its three color channels. The detector searches half-size frames. The refiner receives 32 × 32 crops at the original window scale. The inferred coordinates and diameters are in window pixels. Inference never reads the supervised projections.
- Training uses seed 1862, two epochs per network, batches of 128, AdamW and cosine decay. The initial learning rates are 0.00018 for DenseBall and 0.00012 for PrecisionNet. Each `models/ball/training.json` records the ordered sample digest, loss history, and starting and final checkpoint hashes. GPU training can vary across runs.
- Use [the measurement code](../rust/lead/src/spin_evidence/dual.rs) to fit motion from candidates and [the paired study](../rust/lead/src/spin_evidence/dual/study.rs) to evaluate delivery, spin and landing. No tracker in this experiment can account for a missed recording trigger. The window assumes a localized impact and a calibrated camera.

## Check for regressions on other images

The [launch benchmark v1](LAUNCH-BENCHMARK.md) transfer check used the original horizontal RGB research pipeline with a fixed solver, preprocessing and shots. Launch-v1 inference remains retired. To reproduce the archived comparison from the original frozen submissions, run the following from the repository root.

```sh
for mode in portrait horizontal; do
  cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- benchmark-score dev examples/benchmark/dev-answers.json "private/$mode.json" --baseline private/baseline.json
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
