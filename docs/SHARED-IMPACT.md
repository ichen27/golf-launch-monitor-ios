# Dimple shared impact model

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

**A shared network by itself enables comparisons.** The [seven-iron build](IRON-FLIGHT.md) also uses a private calibration profile to enable guarded flight selection. This section describes the base network. This version learns from numerical simulations. It reproduces nine predictions in Swift, but it has yet to demonstrate reliable spin across the cameras. In the simulated Close Trail replay, the camera calibration met both spin tolerances on 164 of 288 strikes. The confidence-aware model passed 116 and the previous model passed 52.

## Try it on a new shot

Use the regular [Dimple build](../iOS/README.md#unity-graphics-in-swingscope) with the appropriate camera models. Set the user-defined Xcode build setting `DIMPLE_SHARED_IMPACT` to the absolute path of the trained `SharedImpact.json`. Use a private export folder outside Fixtures. The build checks the shapes, weights and network fingerprint, stages that one file, and removes it on the next build without the setting.

Capture a regulation shot with a supported club. Open the saved shot's **Impact** or **Data** tab and expand **Compare impact estimates**. The first value is the saved camera reading. The second is the model's estimate. The seven-iron build labels selected results **Used for flight**. Inferred club fields and the optical check remain available for review but cannot influence the independent estimate. An unscored launch can have an estimate for comparison. It stays unscored.

The app saves this snapshot once in `shot.json`. A missing model or unsupported shot can still show **Impact evidence** with a reason. Foam, demo, incomplete launches and manual Behind analyses do not receive a comparison. The analysis is attached to session shots, not standalone clip archives. Existing shots decode without it. No training, data upload or model download runs on the phone.

## What each camera contributes

[SharedImpactCapture](../iOS/App/SharedImpactCapture.swift) normalizes speeds to mph, angles to degrees and offsets to mm. Positive means right, upward or toward the toe under the documented right-handed setup. All four inputs include ball speed, elevation and start direction when available.

| Position | Potential additional inputs | Treatment |
| --- | --- | --- |
| Behind | Head speed, path, attack, face, dynamic loft and two offsets from the silhouette model | Exclude delivery inferred by the launch-only zone fallback. |
| Standard Trail | Speed, path and attack with predicted absolute errors, plus independently tracked contact offsets | Keep angle gates. Exclude the orientation inferred by collision physics. |
| Lead | Speed, path, projected face and displacement from the visible edge center | Mark projections separately. The model estimates face-centered coordinates. |
| Closer Trail | Speed, path, face, loft and both offsets | Read the calibration's per-field motion mask. Require club evidence and a Driver or 7 iron. |

A reading has a value, source, optional estimated absolute error and optional confidence weight. An unavailable field has no entry. Only Trail currently supplies detector error scales. Unknown errors have a separate encoding. A reported error is not a device-calibrated confidence interval. Even an estimated field with image support can share information with the ball fit.

The training profiles are Driver, 3 wood, 5 wood, 4 through 9 iron, PW, GW, SW and LW. Explicit degree-labeled wedges, hybrids, unselected clubs and other profiles remain outside this model. The camera's normal handling is unchanged. No new inference of face closure rate, dynamic lie or acceleration is claimed.

## How confidence changes a prediction

A **confidence weight** describes how much to preserve one camera measurement on this swing. It ranges from 0 to 1. These are provisional engineering assumptions. They have not been calibrated on real phones. The saved evidence shows the original value and its weight, including in VoiceOver. Older shots still open.

* Behind uses the selected ball track, frame coverage, center and diameter precision, fit error and club silhouette visibility. The initial speed weight exceeds the face weight. A short or inconsistent club track reduces support.
* Standard Trail retains the predicted absolute errors for speed, path and attack separately. A pre/post-impact mismatch lowers confidence in the affected contact axis.
* Lead and Close Trail use the spread of plausible launch fits. Lead also uses edge fit, normal consistency and image support. Close Trail checks the club silhouette before and after impact. Its initial face and loft weights exceed its speed weight.

The [camera profiles](../vision/shared_confidence.py) match the Swift defaults. Where the detector predicts an absolute error `e`, its weight starts at `1 / (1 + (e / h)²)`. The half-weight scale `h` uses the same units as that field. The track quality multiplies this weight. Unknown quality leaves the initial weight unchanged. Projected edges get a further factor of 0.65. Missing readings and estimates derived from other values supply no independent evidence. Optical spin never enters the network.

The model sees ten weights in the same order as the ten measurements. Unknown weights use −1. The model also receives the original availability flags. A club field with weight 0.9 takes 10% of the network’s proposed change. A weight of 1 preserves the reading exactly. Missing fields use the full prediction. The same rule operates during training, before contact physics and spin correction. Launch weights inform these estimates while the measured ball launch remains fixed. Version 1 exports still run with their original behavior and ignore confidence.

## Model and safety checks

1. The [Swift predictor](../iOS/Core/SharedImpact.swift) and [Python predictor](../vision/shared_impact.py) encode ten values, ten presence bits, ten error scales, ten projection flags, four camera flags and thirteen club flags. Version 2 appends ten confidence weights. Inputs outside the supported ranges are masked. Missing launch or an unsupported camera and club combination prevents prediction.
2. A 67 → 64 → 48 → 7 neural network (57 inputs in v1) estimates corrections to observed or initial delivery coordinates. In order, these recover club speed, path, attack, face, dynamic loft, horizontal contact and vertical contact. Both hidden layers use ReLU. This model consumes outputs of existing camera trackers. It does not locate a club in pixels.
3. [HorizontalDelivery.forward](../iOS/Core/HorizontalDelivery.swift) applies the same dry contact law on the phone and during training. It rejects out-of-profile head motion and contact outside the supported ellipse. A difference above 18 mph or 8° on either angle between simulated and observed launch rejects the estimate. These are consistency screens, not accuracy targets.
4. A 79 → 64 → 48 → 2 network (69 inputs in v1) uses the original measurement vector, reconstructed delivery, three launch differences and two signed spin components. It corrects backspin and lateral spin in units of 1,000 rpm. The final magnitude must be 250–16,000 rpm with absolute axis at most 65°. The observed ball launch never changes.
5. The saved estimate has no path to flight or scoring. Optical-only mode disables it. Optical measurements and the recorded estimate are excluded from both networks. Camera spin policies, no-reads, physics and game checkpoints remain intact.

## Reproduce

Use the repository's Python 3.13 environment with `requirements-vision.txt`, Node and Swift. This run used PyTorch 2.15.0 on CPU, Node 24.22.3 and Swift 6.1.2 on Linux. Keep exports and reports private. Fit into new directories.

```sh
python -m vision.shared_train fit private/confidence --recipe confidence
python -m vision.shared_train fit private/unweighted --recipe unweighted
python -m vision.shared_train score private/confidence/SharedImpact.json --split dev3 > private/confidence/dev3.json
python iOS/Tools/check-shared.py private/confidence/SharedImpact.json
# Reproduce the two earlier v1 models.
python -m vision.shared_train fit private/paired --recipe paired
python -m vision.shared_train fit private/varied --recipe varied
for run in private/paired private/varied
do
  python -m vision.shared_train score "$run/SharedImpact.json" --split dev2 > "$run/dev2.json"
done
# Run on the independent test panel only after freezing both candidates.
for run in private/paired private/varied
do
  python -m vision.shared_train score "$run/SharedImpact.json" --split test2 > "$run/test2.json"
  python -m vision.shared_replay "$run/SharedImpact.json" > "$run/archive.json"
done
for run in private/varied private/unweighted private/confidence
do
  python -m vision.shared_train score "$run/SharedImpact.json" --split test3 > "$run/test3.json"
  python -m vision.shared_replay "$run/SharedImpact.json" > "$run/archive.json"
done
python iOS/Tools/check-shared.py private/varied/SharedImpact.json
bash iOS/Tools/check-horizontal.sh
bash ci/run.sh
```

The portable app uses the JSON networks natively in Swift. For optional Core ML exports, install `coremltools==9.0` separately and run `python -m vision.shared_coreml private/confidence/SharedImpact.json private/confidence/coreml`. These two model files use the encoded vectors. The app still needs the Swift contact solver between them. On macOS the exporter also tests Apple's CPU runtime. For v2, 358 serialized probes passed on Linux. Swift and Python agreed on all 3,515 inputs including invalid, missing, full and zero confidence probes. Maximum absolute prediction difference was below 0.000000001. The full iOS UI and Apple runtime still need verification.

## Version 2 evaluation

The new panels use disjoint seeds starting at 136, 137 and 138 million for training, development and testing. A simulated track can have well-supported and weak fields at once. Synthetic quality and measurement noise depend on the same acquisition conditions. The model never receives observed error against the reference. None of these simulations validate a real camera.

Both new training runs used 66,000 events, 32 epochs and the same split by swing and collision law. The unweighted comparison retrained the original architecture on exactly the same simulated observations, retaining its existing detector error inputs. The confidence model also consumes field weights and scales delivery corrections. Its ID is `d3fd98403bb0516a124866d8a3c9780678a06f01bf4323ef63eae2ca4fe3aa24`.

On `test3`, all three models used the same 11,000 events, including 657 whiffs. Each strike was simulated under three collision laws. Close Trail covers only Driver and 7 iron. Repeated views and laws are correlated. A pass requires errors within 300 rpm and 5° on the same shot. A missing estimate counts as a failure. The table reports passes, followed by coverage in the last column.

| View | Strike observations | Earlier v1 | Retrained v1 | Confidence v2 | v2 readings |
| --- | ---: | ---: | ---: | ---: | ---: |
| Behind | 31,029 | 6,003 | 6,277 | 6,466 | 28,378 |
| Standard Trail | 31,029 | 6,663 | 7,011 | 7,056 | 28,482 |
| Lead | 31,029 | 5,640 | 5,801 | 5,970 | 28,434 |
| Close Trail | 15,507 | 2,434 | 2,631 | 2,790 | 11,501 |
| Total | 108,594 | 20,740 | 21,720 | 22,282 | 96,795 |

Total reads were 97,161 for earlier v1 and 96,719 for retrained v1. The confidence model passed 562 more observations than the retrained control. This is a single training run for each model. Whiffs have no launch by construction. The per-field reports compare measured and reconstructed error on matched readings within confidence bands.

The archived Close Trail replay has 255 common reads. Mean spin error fell from 625 rpm in earlier v1 to 433 in retrained v1 and 371 in v2. Pass counts were 52, 95 and 116, respectively. The calibrated camera still leads at 164. The older standard Trail grid moved from 4 to 16 passes with v2, while its repeat moved from 4 to 2. These are diagnostic replays. Archived shots lack the new tracking quality measurements, so they use nominal camera weights and any available detector errors. The archive influenced development and cannot substitute for an independent phone test.

## Earlier v1 experiments

### Simulation design

The [generator](../vision/shared_data.py) creates multiple observations of one physical delivery. A draw varies calibration error, lighting, blur, visibility, occlusion and evidence quality. These are assumed perturbations of measurements. There is no pixel rendering, detection benchmark or real reference data in this training run. Whiffs have no launch by construction.

Every 44-event block includes all thirteen profiles. Driver and 7 iron make up half the events and include closer Trail. The remaining profiles use three views. The four views stay together throughout splitting. The two-stage fit assigns two blocks out of three to delivery learning. The remaining blocks supply unseen reconstructed deliveries for spin correction. The loss is smooth L1 on scaled residuals, trained for 32 epochs with AdamW.

The first paired model draws one of two JS contact laws per seed from 130,000,000. The archived camera simulation exposed poor transfer to a different contact response. The revised model draws from three laws, adding variable restitution, friction and the contact arm used by the camera studies. It uses fresh events starting at 133,000,000. The training draws changed as well as the collision mix. Both runs use 66,000 events each. The revised fit used 130,967 delivery rows and 64,615 correction rows. No archived measurements or labels were supplied to training.

The development comparison used 11,000 new events starting at 134,000,000. Across the three laws, joint passes increased from 17,517 to 17,897 of 109,011 strike observations, with large gains on the offset law and losses on both earlier laws. We selected the broader training distribution for further comparison. Its network ID is `6390646336c9c0f16e7369e58712cd79bb4d8472e87dc4c34dad983e283297e0`. Model files are excluded from Git.

### Independent numerical results

The final panel starts at 135,000,000 and contains 11,000 physical events, including 632 whiffs. Each event was replayed under all three contact laws. The views and alternate outcomes are correlated. A joint pass requires both spin errors to be within 300 rpm and 5°. Each table cell gives joint passes / strikes, including no-reads. The table shows the revised candidate. The existing cameras were not evaluated on this panel.

| Camera | Free head | Range control | Variable offset |
| --- | ---: | ---: | ---: |
| Behind | 1,967 / 10,368 | 2,308 / 10,368 | 842 / 10,368 |
| Trail | 2,169 / 10,368 | 2,563 / 10,368 | 904 / 10,368 |
| Lead | 1,917 / 10,368 | 2,251 / 10,368 | 924 / 10,368 |
| Closer Trail | 762 / 5,193 | 882 / 5,193 | 428 / 5,193 |

The revised model passed 17,917 of 108,891 strike observations, versus 17,497 for the paired model. Most predictions missed at least one tolerance. Even for the same simulated strike, Behind and Trail predictions differed by an average of 503 rpm and 6.24° on 8,873 common free-head readings. The report includes all view pairs, separate results with and without club evidence, and errors before and after the spin correction.

### Archived camera comparisons

These replay the existing synthetic camera readings at fixed launch. The archive motivated the third collision law, so the revised replay is a diagnostic. It is no longer independent. Earlier standard Trail rows lack contemporary contact and angle uncertainty data. Only launch and supported club speed plus its error are available to the shared model. There are 96 distinct standard Trail strikes across the two correlated panels.

| Panel | Strike observations | Recorded reads | Shared reads | Recorded passes | Initial shared passes | Revised shared passes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Closer Trail | 288 | 255 | 255 | 164 | 1 | 52 |
| Standard Trail grid proxy | 432 | 361 | 424 | 18 | 0 | 4 |
| Standard Trail repeat proxy | 144 | 122 | 143 | 7 | 0 | 4 |

On the same 255 closer Trail readings, mean absolute error was 254 rpm and 2.54° for the recorded calibration and 625 rpm and 4.51° for the revised model. The first shared model had 1,447 rpm and 5.00° error. These archives provide no direct comparison against the active Behind and Lead models. No archived whiff had a usable launch.

## Before changing gameplay

Run the [independent phone validation](SHARED-VALIDATION.md). Compare each position on paired attempts, including missed triggers, unsupported fields and false positives. Verify face and strike coordinates independently with marked impacts. Reserve entire sessions and clubs for testing. Separate marked and plain balls. Calibrate error estimates on real phone observations, then evaluate a frozen version on new days. Require improved joint passes per attempt without sacrificing coverage or accepted optical readings before routing a prediction to gameplay.
