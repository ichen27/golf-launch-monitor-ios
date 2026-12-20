# Dimple · three-position Omniverse refit

This offline experiment asks whether fitting a separate camera model for each physical position helps on a new group of swings and on previously reviewed recordings. The follow-up [iPhone integration](RTX-LIVE.md) describes the live model pack, scoring checks and rollback.

## Data and independence

Each of 39 club selections has 30 training, 4 development and 6 new evaluation attempts from Behind, Trail and Lead. A group consists of two attempts at a shared camera placement. Keep the entire group, all positions, all derivatives and all modalities in the same partition. The main split contains 585, 78 and 117 groups respectively. Training has 780 strikes plus 390 controls. Development has 78 strikes plus 78 controls. Evaluation has 156 strikes plus 78 controls. Test cases span ground and tee setups. The 15% evaluation partition replaces all previously reviewed evaluation families.

The main source is a path-traced Omniverse range. A club reuses its environment and geometry. The held-out variables include the delivery and camera placement. This design cannot establish transfer to a new environment. Each 192 × 192 RGB camera sample contains 27 poses including 16 consecutive 240 Hz exposures around impact. Separate MP4s pack these with a fixed GOP. Only the pass runs in consecutive sensor time. The stream builder expands the independently authored dwell times, placement and pass, introduces camera bumps and preserves tracker state across each pair. Held frames can make synthetic detection artificially easy.

The camera transform applies variable blur, gain, flicker, paired noise maps and H.264 compression. Lead uses a grayscale conversion and borrowed Trail response. One additional native-format indoor seven-iron render provides appearance supervision across the three views. It counts as one training swing. No club-delivery labels are assumed for that capture. See [camera capture](https://github.com/ichen27/golf-launch-monitor-ios/blob/7c1b4e58b6e6cb0a4325bb3e5efb86dca0afade5/docs/OMNI-PHONE.md) for what was measured and what is approximate.

## Models and controls

| Per position | Input and evaluation |
| --- | --- |
| BallNet, DenseBall and PrecisionNet | Ball patches and proposals. PrecisionNet depends on DenseBall. Report missing returns and eligible centers within 3 px. Geometric overlap is a visibility proxy. |
| Stationary setup BallNet | A 32 px grayscale patch around an image-derived initial mark. Compare on accepted marks as well as over all eligible setups. |
| Single-frame and temporal forests | Continuous video, no contact clock or oracle setup. Compare with the two historical pooled detectors on identical streams. |
| Aligned registration | Seven samples at a supplied nominal impact window. Compare with the earlier frozen classifier. |
| 14 conditional regressors | Known club and tee, seated and empty images and aligned pass. Estimate initial speed, elevation, direction, spin, axis, club speed, path, attack, face, dynamic loft, two impact offsets, carry and offline. |

Scalar targets use the simulator's delivery, launch and flight fields. Compare with training-club medians and a separate set of 14 settings-only regressors. For the image comparison, positive paired differences mean lower absolute error with video. Intervals resample complete families 2,000 times. Estimates on control windows are conditional outputs, never evidence of registration. Spin is inferred from image and setting correlations. These videos do not resolve physical ball markings.

Two additional networks use the existing [SharedImpact](https://github.com/ichen27/golf-launch-monitor-ios/blob/7c1b4e58b6e6cb0a4325bb3e5efb86dca0afade5/docs/SHARED-IMPACT.md) v1 schema. Use camera predictions made on training families absent from each underlying fit. Withhold the correction fold from all delivery-stage fits. These networks see ten camera estimates with unknown error scales. Exactly 13 club labels match the schema. Return no reading on every other label. Do not use a different club as a substitute.

The three camera pipelines share event IDs. Never treat the angles as independent samples. Select firing thresholds on synthetic development only by minimizing misses plus three times false alarms, breaking ties toward the higher threshold. For continuous detection, count one timely trigger from two frames before through 32 frames after the reference or optical bracket. Count all unmatched triggers, including duplicates. Report the phone replay separately. This historical development panel has 93 recordings and no Lead recordings.

## Reproducing a private run

Use Python 3.13 with the repository requirements, OpenCV with FFmpeg, PyTorch, Node, Swift and the FFmpeg binary. The source requires the prior continuous archive, phone pilot, newly authored plans, rendered panels and previous exposure inventories. Personal videos, answer keys, private weights and prior exposures stay outside Git. See [the split protocol](https://github.com/ichen27/golf-launch-monitor-ios/blob/7c1b4e58b6e6cb0a4325bb3e5efb86dca0afade5/docs/MEASUREMENT-SPLITS.md) and [measurement standard](https://github.com/ichen27/golf-launch-monitor-ios/blob/7c1b4e58b6e6cb0a4325bb3e5efb86dca0afade5/docs/MEASUREMENT-STANDARD.md). A reviewer without the archives can run the fixture suite.

```sh
python -m unittest discover -s tests -p 'test_rtx*.py'
```

Use a new output directory and a predeclared run card. PRIOR is the original continuous experiment. FRESH is an independent temporal plan. PHONE is the three-view indoor pilot. Supply the same complete list of earlier exposure manifests in the same order to authoring and both audits.

```bash
set -eu
python -m vision.rtx_edition "$RUN" --author "$PRIOR" "$FRESH" "$PHONE" --exposed "${EXPOSED[@]}"
cp "$CARD" "$RUN/RUN.md"
python -m vision.rtx_edition "$RUN"
python -m vision.rtx_data "$RUN"
python -m vision.rtx_audit "$RUN" --exposed "${EXPOSED[@]}"
for arm in ball setup temporal metrics control shared; do
  python -m "vision.rtx_$arm" "$RUN" train
done
python -m vision.rtx_register "$RUN" train --baseline "$REGISTER"
```

Render only the replacement plans from RUN/plans using the [continuous RTX capture pipeline](https://github.com/ichen27/golf-launch-monitor-ios/blob/7c1b4e58b6e6cb0a4325bb3e5efb86dca0afade5/docs/TEMPORAL-CAMERA.md). Verify each source transfer against the renderer SHA-256 and supply its original clubNN.npz filename. Supply the historical bag audit/streams.json as PRIOR_BAG_STREAMS for both variants of every previous camera event. Numeric-only exposure records have no video bytes. They remain part of the original event, family and seed checks. Execute the stages in order.

```bash
for panel in "$CAPTURE"/club??.npz; do
  python -m vision.rtx_data "$RUN" --new "$panel"
done
python -m vision.rtx_audit "$RUN" --full --camera-assets "$PRIOR_BAG_STREAMS" --exposed "${EXPOSED[@]}"
for stage in freeze predict score; do
  python -m vision.rtx_run "$RUN" "$stage"
done
```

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

None improved on the reference for core regulation strikes. Retain the previous app weights. To reproduce a transfer, unpack only the locked development clips under DEV with dev-inputs.json. Run this for each position name in lowercase.

```bash
python -m vision.benchmark_run "$DEV" dev "$RUN/ball/$VIEW-DenseBall.pt" "$RUN/ball/$VIEW-PrecisionNet.pt" "$VIEW-dev.json" --device mps
python -m vision.benchmark_score dev examples/benchmark/dev-answers.json "$VIEW-dev.json" --baseline examples/benchmark/dev-example.json
```
