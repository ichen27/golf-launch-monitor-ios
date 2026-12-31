# Dimple · three-position Omniverse refit

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

This offline experiment asks whether fitting a separate camera model for each physical position helps on a new group of swings and on previously reviewed recordings. The follow-up [iPhone integration](RTX-LIVE.md) describes the live model pack, scoring checks and rollback.

## Data and independence

Each of 39 club selections has 30 training, 4 development and 6 new evaluation attempts from Behind, Trail and Lead. A group consists of two attempts at a shared camera placement. Keep the entire group, all positions, all derivatives and all modalities in the same partition. The main split contains 585, 78 and 117 groups respectively. Training has 780 strikes plus 390 controls. Development has 78 strikes plus 78 controls. Evaluation has 156 strikes plus 78 controls. Test cases span ground and tee setups. The 15% evaluation partition replaces all previously reviewed evaluation families.

The main source is a path-traced Omniverse range. A club reuses its environment and geometry. The held-out variables include the delivery and camera placement. This design cannot establish transfer to a new environment. Each 192 × 192 RGB camera sample contains 27 poses including 16 consecutive 240 Hz exposures around impact. Separate MP4s pack these with a fixed GOP. Only the pass runs in consecutive sensor time. The stream builder expands the independently authored dwell times, placement and pass, introduces camera bumps and preserves tracker state across each pair. Held frames can make synthetic detection artificially easy.

The camera transform applies variable blur, gain, flicker, paired noise maps and H.264 compression. Lead uses a grayscale conversion and borrowed Trail response. One additional native-format indoor seven-iron render provides appearance supervision across the three views. It counts as one training swing. No club-delivery labels are assumed for that capture. See [camera capture](OMNI-PHONE.md) for what was measured and what is approximate.

## Models and controls

| Per position | Input and evaluation |
| --- | --- |
| BallNet, DenseBall and PrecisionNet | Ball patches and proposals. PrecisionNet depends on DenseBall. Report missing returns and eligible centers within 3 px. Geometric overlap is a visibility proxy. |
| Stationary setup BallNet | A 32 px grayscale patch around an image-derived initial mark. Compare on accepted marks as well as over all eligible setups. |
| Single-frame and temporal forests | Continuous video, no contact clock or oracle setup. Compare with the two historical pooled detectors on identical streams. |
| Aligned registration | Seven samples at a supplied nominal impact window. Compare with the earlier frozen classifier. |
| 14 conditional regressors | Known club and tee, seated and empty images and aligned pass. Estimate initial speed, elevation, direction, spin, axis, club speed, path, attack, face, dynamic loft, two impact offsets, carry and offline. |

Scalar targets use the simulator's delivery, launch and flight fields. Compare with training-club medians and a separate set of 14 settings-only regressors. For the image comparison, positive paired differences mean lower absolute error with video. Intervals resample complete families 2,000 times. Estimates on control windows are conditional outputs, never evidence of registration. Spin is inferred from image and setting correlations. These videos do not resolve physical ball markings.

Two additional networks use the existing [SharedImpact](SHARED-IMPACT.md) v1 schema. Use camera predictions made on training families absent from each underlying fit. Withhold the correction fold from all delivery-stage fits. These networks see ten camera estimates with unknown error scales. Exactly 13 club labels match the schema. Return no reading on every other label. Do not use a different club as a substitute.

The three camera pipelines share event IDs. Never treat the angles as independent samples. Select firing thresholds on synthetic development only by minimizing misses plus three times false alarms, breaking ties toward the higher threshold. For continuous detection, count one timely trigger from two frames before through 32 frames after the reference or optical bracket. Count all unmatched triggers, including duplicates. Report the phone replay separately. This historical development panel has 93 recordings and no Lead recordings.

## Reproducing a private run

To audit a private edition, set `RUN` to the working copy and `EXPOSED` to the same ordered Bash array of prior exposure files used for authoring. The first command checks the fit inputs. After fitting and completing the replacement captures, set `PRIOR_BAG_STREAMS` to the matching camera history and run the full check before freezing the submission. These checks write verification receipts in `protocol/` and the full check also writes the asset inventory. Preserve the frozen archive separately.

```bash
cargo run --locked --manifest-path rust/lead/Cargo.toml -- rtx-audit "$RUN" --exposed "${EXPOSED[@]}"
# At the full verification step
cargo run --locked --manifest-path rust/lead/Cargo.toml -- rtx-audit "$RUN" \
  --full --camera-assets "$PRIOR_BAG_STREAMS" --exposed "${EXPOSED[@]}"
```

The [dated run card and source inventory](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/cec19469e8f970729d14cfdd648ba89f1b41f364/docs/RTX-REFIT.md#reproducing-a-private-run) preserve the original archive dependencies, exposures, roles and execution order. Use the original frozen three-view dataset, distinct output directories, FFmpeg, Node and the [Rust tensor runtime](../rust/vision/README.md). A development window or known trigger time is privileged information. Keep it out of continuous detector comparisons.

1. Use the [archived clip reader](../rust/lead/src/venue/flight_study/movie/rtx.rs) to check source hashes, roster, timing and split. It exposes RGB and labels separately.
2. Use [registration](../rust/lead/src/zones/register.rs), [RGB detector fitting](../rust/vision/src/zones/fit.rs) and [setup fitting](../rust/vision/src/setup/zones.rs) on the authorized training inputs. Freeze the checkpoints and development threshold before predicting. The registration arm preserves its separate earlier model.
3. Save the predictions and their hashes before opening test labels. For each arm call its scorer on the verified archive. Include every no-read, false response and excluded pose.

```sh
cargo test --release --locked --manifest-path rust/lead/Cargo.toml --lib zones::
cargo test --locked --manifest-path rust/vision/Cargo.toml --lib zones:: -- --test-threads=1
```

The [Rust run coordinator](../rust/vision/src/rtx_run.rs) seals the seven sets of predictions before scoring. With the full private archive available, set `LEAD_RTX` and follow the [archived data checks](../rust/vision/README.md#reproduce-archived-comparisons).

The run stores model artifacts and training manifests under each arm, the full video audit in protocol, and hash receipts in frozen.json and predictions.json. The predictors consume decoded pixels and declared settings. Scoring opens the held-out key only after all returns have been sealed. Treat newly scored families as exposed on the next run.

The aligned regressors require a club, a setup view and an impact window unavailable in the [locked launch benchmark](LAUNCH-BENCHMARK.md). Three separate development transfer checks use only DenseBall and PrecisionNet with the benchmark's original calibrated trajectory solver. They test the weights on the same rear-biased clips. They do not evaluate true Trail or Lead placements. No official v1 test submission or deployment is implied.

## Frozen weight transfer · launch v1 development

These are four runs on the same benchmark cameras. The row names identify which weights the solver used. The baseline is the published development example. A pass requires all three launch tolerances on a single attempt. Failures include no-reads.

| Weights | Core passed / 240 | Core no-reads | Stress passed / 60 | Foam passed / 60 | False launches / 40 controls |
| --- | ---: | ---: | ---: | ---: | ---: |
| Published example | 223 | 2 | 54 | 8 | 0 |
| Behind | 151 | 16 | 29 | 14 | 1 |
| Trail | 113 | 47 | 25 | 17 | 2 |
| Lead | 60 | 94 | 19 | 4 | 3 |

None improved on the reference for core regulation strikes. Retain the previous app weights. Use the existing frozen submissions for each position in lowercase. Launch-v1 inference remains retired.

```bash
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- benchmark-score dev examples/benchmark/dev-answers.json "$VIEW-dev.json" --baseline examples/benchmark/dev-example.json
```
