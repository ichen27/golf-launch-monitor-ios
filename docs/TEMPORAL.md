# How much does more training help a launch transformer?

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

[Download weights and data](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/tag/temporal-launch-v1) · [Test scorecard](../examples/temporal/test.json) · [Development scorecard](../examples/temporal/development.json) · [Frozen study plan](../examples/temporal/PROTOCOL.md)

**Keep the existing iOS models for now.** Raising the transformer training budget from 4,000 to 96,000 simulated clips reduced validation error on apparent diameter by about 26%. It produced six and seven more successful launches on the same 1,200 core strikes across the two training seeds. Both paired intervals include zero. This experiment leaves a small improvement plausible. It does not establish that the larger training run or attention is necessary.

The baseline already passed **1,141 of 1,200 (95.08%)** with the Python tracker and calibrated synthetic input. The 96k transformer passed **1,151 (95.92%)** and **1,149 (95.75%)**. These rates describe [launch benchmark v1](LAUNCH-BENCHMARK.md). The iOS tracker, acceptance rules, capture timing and real camera conditions can change the outcome.

![Difference in launch success rate between the 96k transformer and four controls for each training seed](../examples/temporal/paired.svg)

## What changed on the same shots?

The [method](https://github.com/ichen27/physics-informed-ml-golf-sim/commit/4d1a21c) and [checkpoint hashes](https://github.com/ichen27/physics-informed-ml-golf-sim/commit/542dfc5) were published before held-out inference. The evaluator scored all 24 submissions together. A gain means the candidate passed a shot the comparison model failed. A loss means the reverse. Intervals resample shots within each environment and shot group. Both runs share the same clips, so each uses the original denominator.

| 96k transformer compared with | Seed | Gains | Losses | Change in percentage points | Paired 95% interval |
| --- | ---: | ---: | ---: | ---: | ---: |
| 4k transformer, primary | 417 | 15 | 9 | +0.50 | −0.25 to +1.25 |
| 4k transformer, replication | 819 | 19 | 12 | +0.58 | −0.33 to +1.50 |
| CNN baseline | 417 | 20 | 10 | +0.83 | 0.00 to +1.75 |
| CNN baseline | 819 | 22 | 14 | +0.67 | −0.25 to +1.67 |
| 96k TCN | 417 | 13 | 9 | +0.33 | −0.42 to +1.08 |
| 96k TCN | 819 | 19 | 8 | +0.92 | +0.08 to +1.83 |

- **Attention and training scale.** The transformer finished ahead of the same-budget temporal convolutional network (TCN) in both runs. Only the second interval excludes zero. The 96k hybrid had the highest single score and tied the baseline on its second seed. Comparisons beyond the primary test are exploratory, with no adjustment for searching across candidates.
- **Smaller candidate.** The geometry-regularized TCN trained on 4k clips gained nine shots and lost one against the baseline, then gained eight and lost one. Its paired intervals were +0.17 to +1.17 and +0.17 to +1.08 points. It uses about one eighth as many trainable parameters as the transformer. Its worst speed errors increased to 33.07 and 32.58 mph. Confirm it on fresh attempts before adoption.
- **Drivers.** The baseline passed 157/200 drivers and 984/1,000 other core shots. Drivers accounted for 43 of 59 failures, including four no-reads. The 96k transformer passed 164 and 167 drivers. Across the other groups it passed 987 and 982. These subgroup findings came after scoring.
- **Error tails.** Among returned core readings, baseline 90th percentile and worst speed errors were 1.64 and 31.66 mph. With the 96k transformer they were 1.67 and 24.97 mph, then 1.65 and 26.90 mph. Worst elevation error rose from 3.10° to 3.46° and 3.36°. Average speed error alone would miss those tradeoffs.

**Next test.** Keep v1 for regression. Compare the baseline, geometry TCN and transformer on new reserved trials, with a separate driver panel and consecutive real attempts paired to an independent launch monitor. Check fast shots, exposure, how long the ball stays visible and camera calibration. To isolate training diversity, give the small set the same number of optimizer updates as the large set. A separate full-video study would need to allow the network to change the track itself.

## All held-out results

Each pair gives seeds 417 and 819, in that order. Counts show successes unless labeled otherwise. A pass requires speed within 3 mph and **both** angles within 1.5° on the same shot. Missing readings count as failures. False launches are readings on whiffs. Speed MAE uses returned core readings only. The [full scorecard](../examples/temporal/test.json) includes no-reads, inaccurate readings, errors for each axis, intervals and paired comparisons by panel.

| Model and training clips | Core / 1,200 | Stress / 300 | Foam / 300 | False / 200 | Core misses | Speed MAE (mph) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Original regulation fit | 1141 | 258 | 51 | 0 | 6 | 0.672 |
| Baseline with foam physics | 1141 | 258 | 298 | 0 | 6 | 0.672 |
| Frame · 4k | 1145 / 1143 | 258 / 257 | 297 / 297 | 0 / 0 | 5 / 5 | 0.698 / 0.697 |
| Blur CNN · 4k | 1147 / 1147 | 259 / 259 | 298 / 298 | 0 / 0 | 6 / 6 | 0.690 / 0.653 |
| Geometry · 4k | 1149 / 1148 | 259 / 259 | 298 / 298 | 0 / 0 | 7 / 6 | 0.665 / 0.688 |
| TCN · 4k | 1150 / 1146 | 259 / 259 | 298 / 298 | 0 / 0 | 6 / 6 | 0.666 / 0.672 |
| Hybrid · 4k | 1148 / 1146 | 260 / 259 | 298 / 298 | 0 / 0 | 7 / 6 | 0.679 / 0.687 |
| Transformer · 4k | 1145 / 1142 | 259 / 256 | 298 / 298 | 0 / 0 | 6 / 6 | 0.685 / 0.685 |
| Hybrid · 24k | 1147 / 1150 | 260 / 260 | 296 / 297 | 0 / 0 | 6 / 7 | 0.681 / 0.667 |
| Transformer · 24k | 1147 / 1149 | 261 / 259 | 298 / 297 | 0 / 0 | 7 / 5 | 0.670 / 0.653 |
| TCN · 96k | 1147 / 1138 | 259 / 260 | 298 / 297 | 0 / 0 | 6 / 5 | 0.636 / 0.703 |
| Hybrid · 96k | 1153 / 1141 | 258 / 260 | 297 / 297 | 0 / 0 | 4 / 7 | 0.651 / 0.687 |
| Transformer · 96k | 1151 / 1149 | 260 / 257 | 298 / 298 | 0 / 0 | 5 / 6 | 0.655 / 0.667 |

The jump from 51 to 298 successful foam readings comes from changing the Python solver alone. With the mass-aware solver the baseline and both 96k transformer runs all passed 298. Every candidate rejected all 200 whiffs. These are pre-cut clips with a stationary ball and passing club. They cannot establish false-trigger rates during a range session.

### Desktop inference cost

On an M4 Mac mini with 16 GB of unified memory, [50 development clips after three warmups](../examples/temporal/timing.json) took 196.3 ms median and 240.7 ms p95 for the baseline. The 96k transformer took 197.0 and 241.7 ms for seed 417, then 196.5 and 242.0 ms for seed 819. The shared decode, GPU detection, tracking and feature extraction took 182.4 ms median. Each candidate's CPU refinement and fit was timed separately and added to the same clip's shared cost. This charges the baseline for shared feature extraction too. Small timing differences can reflect noise.

Peak process RSS was 1,015 MiB with all heads loaded. A [separate sample while test inference was running](../examples/temporal/timing-concurrent.json) put baseline median latency at 348 ms. These measurements exclude model loading and file integrity checks. They do not estimate standalone model memory, iPhone latency or thermal slowdown.

## What was trained

Each candidate adds a trainable measurement head to the same [DenseBall and PrecisionNet](TRAJECTORY.md) checkpoints (480,298 frozen parameters). DenseBall searches the full frame. The existing tracker links proposed ball positions. The head reads a 192-value PrecisionNet representation from a crop that follows each linked ball, along with its center offsets, diameter, uncertainty and camera settings. Temporal heads also see previous and next displacements, apparent diameter changes and row-corrected timing. Each head can adjust the horizontal center, vertical center and apparent diameter by up to one pixel each. Original track selection and uncertainty scales stay fixed.

| Head | Additional parameters | What the head learns |
| --- | ---: | --- |
| Frame | 47,237 | Per-frame correction without neighboring measurements |
| Blur CNN | 72,709 | Two temporal convolutions and an auxiliary exposure-scaled image displacement target |
| TCN | 154,245 | Three temporal convolutions with dilations 1, 2 and 4 |
| Geometry | 154,245 | Same TCN with an extra penalty on changes in camera-depth error per second |
| Hybrid | 162,437 | Temporal convolution followed by four-head self-attention |
| Transformer | 1,232,837 | Four self-attention blocks with four heads each, width 192 and learned position embeddings |

This tests refinement of **already detected tracks**. It cannot recover a ball the front end missed. The transformer attends over moving CNN features. The [earlier 99M and 288M networks](SCALING.md) used fixed-position crops. This study did not retrain those networks or pretrain a full-frame video backbone.

### Training and validation

[Protocol](../examples/temporal/PROTOCOL.md) · [Training curves and parameter counts](../examples/temporal/training.json) · [Frozen checkpoint and code hashes](../examples/temporal/frozen.json)

| Source bursts | Usable tracks | Supervised observations | Role |
| ---: | ---: | ---: | --- |
| 4,000 | 3,827 | 20,168 | Matched budget for all six heads |
| 24,000 | 22,966 | 120,501 | Intermediate budget for hybrid and transformer |
| 96,000 | 92,001 | 482,514 | Large runs with a TCN control |
| 4,000 | 3,829 | 19,912 | Separate validation tail for checkpoint selection |

Training uses nested prefixes of the [field archive](FIELD-STUDY.md) with 224 × 144 crops rendered on the original 960 × 540 sensor. The same shots count once in a given budget. Training crops follow jittered simulator positions with at least 60% visibility after impact. Whiffs and tracks with fewer than two usable observations supply no correction targets. During evaluation only the actual CNN proposals and the linked track define crop locations, including badly localized and partially occluded balls. This difference can limit transfer.

The target is the remaining error after the frozen PrecisionNet prediction. The [BlurBall study](https://openaccess.thecvf.com/content/CVPR2026W/CVsports/papers/Gossard_BlurBall_Joint_Ball_and_Motion_Blur_Estimation_for_Table_Tennis_CVPRW_2026_paper.pdf) motivated joint supervision of position and blur. The auxiliary displacement approximates a blur streak using projected velocity and exposure duration. Its supervision comes only from training labels. All temporal heads use this target. Geometry also penalizes the first-order change in inferred depth error with a regulation-sized sphere. This is an auxiliary constraint, separate from the physical launch fit. The head sees up to nine linked measurements at a time. Longer sequences use overlapping windows, spaced four points apart with a final window ending at the last observation. A point receives the mean of its corrections before clipping.

The best validation epoch was the tenth and last for all 22 runs. Longer schedules could change the comparison. For seeds 417 and 819 respectively, transformer validation diameter MAE in pixels fell from 0.1450 and 0.1445 at 4k to 0.1246 and 0.1240 at 24k and 0.1067 and 0.1068 at 96k. The 96k TCN reached 0.1129 and 0.1113. The optimization target measures image accuracy. The benchmark asks whether the combined launch estimate meets all three limits. Seeds 417 and 819 change initialization and shuffling. Both use the same fitting, validation and evaluation cases. More clips also mean more optimization steps. An increase in accuracy across these runs cannot be attributed to data diversity alone. Development and test remain completely outside the training cache. The test uses the same renderer family, calibrated geometry and pre-cut bursts as the benchmark. Only real, independently paired attempts can establish phone accuracy.

### Separating foam physics

The original Python fit used regulation-ball aerodynamics for every burst. The common comparison baseline and all candidates use the same regulation model on regulation shots and the mass-dependent short-flight approximation from [PracticeBall](../iOS/Core/Ball.swift) on foam shots. Ball mass is part of the supplied setup. The latter shares drag assumptions with the simulator. This panel measures the foam ball's own launch. It does not measure equivalent regulation carry or validate any foam-to-regulation conversion.

## Reproduce the comparison

[Download research artifacts](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/tag/temporal-launch-v1) · [Checksums](../examples/temporal/SHA256SUMS)

| Archive | Contents |
| --- | --- |
| training-features.zip | 200 shards containing the exact frozen CNN features, launch-independent inputs, correction targets, sequence lengths and source seeds for fitting and validation |
| checkpoints.zip | All 22 trained heads, saved as PyTorch state dictionaries with architecture names |
| predictions.zip | Development and test submissions for every checkpoint and both baselines, without test answers |
| measurements.zip | Cached tracks and corresponding embeddings from benchmark inference. No launch labels. Use these files to rerun all heads without repeating the detector pass |

Run `cargo run --locked --manifest-path rust/course/Cargo.toml --bin temporal-chart` to rebuild the comparison chart from the published test scores. Use stable Rust. The optional checkpoint replay requires native LibTorch 2.10. Use a new directory. Verify downloaded files against the checksum list before extraction. The following quickstart rescores the saved development predictions without loading model weights.

```sh
R=private/temporal-demo
E=examples/temporal
URL=https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/temporal-launch-v1
mkdir -p "$R"
curl -fLsS "$URL/predictions.zip" -o "$R/predictions.zip"
grep '  predictions.zip$' "$E/SHA256SUMS" > "$R/checks"
(cd "$R" && shasum -a 256 -c checks && unzip -q predictions.zip)
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- launch-comparison "$R/dev-round" dev examples/benchmark/dev-answers.json "$E/frozen.json" > "$R/score.json"
cmp "$R/score.json" "$E/development.json"
```

To rerun the trained heads, download the remaining archives and put their contents in the same directory. The comparison script checks file hashes, rejects incomplete rounds and requires the appropriate answer file. The [benchmark evaluator](LAUNCH-BENCHMARK.md) retains test references separately.

```sh
for name in checkpoints measurements training-features; do
  curl -fLsS "$URL/$name.zip" -o "$R/$name.zip"
done
cp "$E/SHA256SUMS" "$R/"
(cd "$R" && shasum -a 256 -c SHA256SUMS && for name in checkpoints measurements training-features; do unzip -q "$name.zip"; done)
cargo run --locked --release --manifest-path rust/vision/Cargo.toml --bin camera-report -- temporal-dev "$R" "$R/replay"
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- launch-comparison "$R/replay" dev examples/benchmark/dev-answers.json "$E/frozen.json"
```


The [Rust archive implementation](../rust/vision/src/trajectory/temporal.rs) accepts the original release manifest byte for byte, checks each model digest and rejects changes to the sealed inputs. The dated reproduction uses the published 22 heads and two controls. New source freezes record the Rust files. To check the full archived development and test submissions locally, point `LEAD_TEMPORAL_V1` at the extracted folder containing all heads, observations and submissions and run `cargo test --locked --manifest-path rust/vision/Cargo.toml --lib complete_paired_observations -- --ignored`.

The retired synthetic training workflow remains isolated from the active model release. Its [aligned crops](../rust/vision/src/trajectory/temporal/data.rs), [training schedule](../rust/vision/src/trajectory/temporal/training.rs), [freeze and prediction](../rust/vision/src/trajectory/temporal/predict.rs) and [latency measurement](../rust/vision/src/trajectory/temporal/frontend.rs) remain available for historical comparisons. Retain seeds 417 and 819 and separate fresh output from released checkpoints. Timings vary across backends.

## Replay agreement

The original submissions remain the record of the comparison. Reports from `camera-report temporal-dev` carry the release digest and a separate `replay` record with the source hashes compiled into the Rust executable. Only the release checkpoint set or a matching Rust freeze is accepted.

The native CPU replay compared 22 heads and two controls on the original masked observations. Each clip appears 24 times. The counts therefore describe model outputs, not independent shots.

| Split | Clips | Model outputs | Original reads | Rust reads | Largest paired speed difference | Largest paired angle difference |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Development | 400 | 9,600 | 8,568 | 8,568 | 0.000061 mph | 0.000136° |
| Test | 2,000 | 48,000 | 43,028 | 43,032 | 0.000263 mph | 0.000174° |

Rust retained every original read. Four test estimates on three clips changed from no-read to read. Two were from TCN 96k seed 417, one from hybrid 4k seed 417 and one from transformer 96k seed 819. Both controls retained identical coverage. In each of the four cases, shifting one corrected image coordinate by 0.000001 pixel could make the bounded fit abstain. This sensitivity check does not establish which numerical operation caused the change. The diagnostic runs only in tests. The solver still allows 100 evaluations, and scoring uses each prediction as returned. Extra reads do not establish better accuracy.
