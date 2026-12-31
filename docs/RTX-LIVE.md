# Earlier Omniverse camera models

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

The launch regressors described below are deprecated for live regulation play. [Live 3D tracking](LIVE-3D.md) uses [native ball observations](NATIVE-DETECTOR.md). The build retains the temporal trigger and independent contact checks. The remaining sections document earlier releases, saved recordings and offline comparisons. The camera toggle has been removed.

## How a shot reaches flight

1. The 240 Hz trigger follows a locked ball in a moving 192 × 192 crop. It can propose motion on Trail, refine confirmed departure timing on Behind, or request a search for an outgoing ball on Lead. A temporal alert alone cannot score. Stationary returns, existing driver checks and uncertain timing still veto shots.
2. The 1080p Behind and Trail solvers use the new setup, proposal and precision networks with their original image shapes. A failed fit can retry the original detector. Lead retains the measured resting scale. On unmarked balls a matched observation can refine the optical track if the fit stays consistent. Otherwise the existing refiner stays available.
3. A worker reads 16 real exposures from seven frames before fitted contact through eight after it. Gaps and repeats near contact invalidate the estimate. A shared convolutional encoder sees the seated and current images and predicts separate heatmaps and center offsets for ball and clubhead. The per-position PrecisionNet proposal needs spatial agreement. If the Behind joint ball response is missing, an observed moving disk within five pixels can corroborate the CNN instead. A conflicting joint response stays rejected.
4. Check club travel locally around contact. Behind requires two moving ball observations. On the side views a ball can exit the crop in one frame. When this happens, require three strong club observations near contact and an independently accepted full-sensor launch before using the delivery estimate. No invisible ball positions are synthesized.
5. The position-specific forests use visual measurements, the captured club and tee height. They estimate 14 quantities. The 3D launch comes from the calibrated camera fit. Reject a large disagreement with the image estimates. The shared model uses the fitted launch and estimated club delivery to reconstruct contact and correct spin. This model supports 13 clubs. Other supported selections use position-specific spin. If the shared model rejects a supported shot, keep the original flight. Dimple integrates the selected spin with the measured launch. Predicted carry and offline distance never override integration.
6. The saved shot includes the crop tracks, estimated metrics, registration score and selected method. The raw impact archive can differ from the scored shot. Inspect the saved shot to see the estimate that fed play. Optical rotation takes precedence. Unsupported cameras, foam, review-only timing and failed launch fits cannot acquire a score through this path. Behind still has 22 launch-only clubs. A supported spin estimate for one of those clubs is review-only.

The feature uses the existing camera geometry, contact and flight solvers. It does not rebuild a golfer's body or infer a full six-degree-of-freedom club pose. The shared image model and chronological trigger run separately. The control classifier trained on a single frame is included for diagnostics.

## Automatic Behind strike confirmation

For automatic upright 240 fps regulation clips with the experimental pack enabled, Dimple checks three signals after capture. This also applies if the launch fit falls back to the original detector.

1. Apple Vision estimates body joints at 11 times from 600 ms before the camera marker through 540 ms after. Rules check for a stable stance and a high–low–high grip path relative to the hips. A practice swing can pass this check.
2. The Behind registration model evaluates two consecutive 16-frame crops centered at the camera marker and one frame later. Either can support contact at the pack threshold. Both windows need regular timestamps. This never moves the fitted impact. A shoe can produce a high response.
3. The portrait solver must supply a linked outgoing track for the same event. The check requires at least three ordered positions, visible displacement and a fit within 1.5 frames of the marker.

Missing evidence withholds the automatic reading. Review shows each signal, including on a clip that could not produce a fit. An old estimate is unchanged by opening Review. Only a current automatic fit can confirm the outgoing track there. Passing all three checks leaves timing, launch, club support and scoring requirements in force. Manual review, foam, continuous recording and other positions retain their existing behavior. Switching off the experimental pack restores the original path for new recordings.

Run BehindSwingMotionTests, BehindContactTests, BehindStrikeTests and PortraitAnalysisTests with the camera assets staged. In a separate field session, include practice swings over a stationary ball, walking across the tee, waggles, short chips, drives and partially hidden hands. Count saved clips, confirmed strikes and valid launches separately. Include missed recordings when measuring live coverage. No new weights are required.

## Experimental video model in Review

In a private build, place the two trained classifiers together in `BehindVideo.json` directly under `PORTRAIT_MODEL_DIR`. Keep the sealed RTX pack unchanged. The staging script checks both classifiers and strips stale copies on the next build if the file is removed. Without the optional file, the original three checks still run. No video is uploaded.

**Review → Video model** shows an additional estimate for automatic Behind clips. Both stages use regularized logistic regression. The first looks for persistent changes to the ball relative to the background in 16 consecutive RGB crops. The second combines this result, two local changes, the grip arc, stance drift and hand visibility from the 11 native poses. It has no access to a launch fit, accepted track, game score, club or reference labels. The trigger supplies the marker and crop location. All three checks for automatic scoring remain independent of this prediction.

The output is **Likely hit** at a score of 0.70 or higher, **Unlikely hit** at 0.30 or lower, and **Unclear** in between or when inputs are insufficient. These are uncalibrated thresholds. There is no separate identification of practice swings, whiffs or types of setup movement. New automatic estimates store the verdict. Opening an older eligible clip can compute it locally without rewriting the saved result.

### Reproduce a private fit

Preflight the combined [source inventories](MEASUREMENT-SPLITS.md) with whole families, recording days and sessions kept together. Keep review data separate from training and all private artifacts outside the checkout. Use stable Rust and a Mac with Xcode. Set `WORK` to a new private directory.

1. Run `bash iOS/Tools/behind-video-features.sh "$WORK/features"`. With no arguments, the executable reads consecutive passes on standard input. Each pass contains 16 frames of tightly packed 192 × 192 RGB bytes in chronological order, starting seven frames before the marker. Use the Behind orientation and crop from RTXCrop. Each output line is an eight-number vector or null. Match labels by verified manifest order.
2. Each training line must contain exactly `id` (unique string), `day` (one ISO recording date for all rows), `features` (the vector or null) and `strike` (Boolean). The fitter rejects unverified rendered data. Use dated camera examples from both classes and fit the local change model with `cargo run --locked --manifest-path rust/lead/Cargo.toml -- behind-video "$WORK/train-crop.jsonl" "$WORK/crop.json"`.
3. Run `"$WORK/features" "$WORK/train-inputs.json" "$WORK/crop.json" > "$WORK/train-features.jsonl"`. The camera manifest is an array of objects with a string `id`, local `movie` path, `anchor` containing unrotated 960 × 540 pixel coordinates `x` and `y`, and `marker` in seconds after the first frame. Join the independent labels by ID after extraction, keeping absent features as null. Include all attempted clips in coverage. Fit the second model with `cargo run --locked --manifest-path rust/lead/Cargo.toml -- behind-video "$WORK/train-joined.jsonl" "$WORK/fusion.json"`.
4. Combine the two unmodified JSON objects under keys `crop` and `fusion` in `BehindVideo.json`. Freeze this export before evaluation. Supplying it instead of `crop.json` in step 3 returns a verdict for each clip. Report unavailable and unclear outcomes separately from incorrect predictions. Do not treat a pass on simulated misses as field verification.

## Historical private export

Start with the [iPhone build prerequisites](../iOS/README.md), including the correct Unity player and original models. Use a frozen [three-position refit archive](RTX-REFIT.md) and the [Rust and native LibTorch environment](../rust/vision/README.md) on macOS. Set ARCHIVE to the archive root, WORK to an empty private output directory and PACK to a new directory outside the checkout. Keep exports and camera recordings private.

The [Rust Core ML exporter](../rust/vision/src/coreml/zones.rs) verifies all twelve training and freeze hashes. In the historical build below, call `export_archived(archive, pack, false)` to stage the three zone bundles and `export_archived(archive, pack, true)` to stage the six native adapters. Both require macOS with Xcode and unused output folders.

The retired [two-head model](../rust/vision/src/joint.rs) remains available through the Rust library functions `reproduce_archived` and `development`. Its [native Core ML export](../rust/vision/src/coreml/joint.rs) verifies both output maps. To check the frozen archive on macOS, set the paths below.

~~~sh
LEAD_RTX="$ARCHIVE" LEAD_JOINT="$WORK/joint" cargo test --locked --manifest-path rust/vision/Cargo.toml --lib -- joint:: --include-ignored --test-threads=1
cargo test --locked --manifest-path rust/vision/Cargo.toml --lib coreml::zones::
LEAD_RTX="$ARCHIVE" LEAD_JOINT="$WORK/joint" LEAD_RTX_FIXTURES="$WORK/fixtures" \
  cargo test --release --locked --manifest-path rust/lead/Cargo.toml --lib -- \
  --include-ignored --test-threads=1 rtx_pack:: rtx_metrics::forest::export::
cp "$WORK/joint/joint.bin" "$PACK/joint.bin"
cp "$ARCHIVE/shared/model.json" "$PACK/SharedImpact.json"
cargo test --locked --manifest-path rust/ios-tools/Cargo.toml -- archive::rtx
~~~

The [measurement exporter](../rust/lead/src/venue/rtx_metrics/forest/export.rs) and [trigger exporter](../rust/lead/src/venue/rtx_pack.rs) retain their respective `export_archived(root, dest)` functions. The tests write to temporary directories and require reference fixtures from the frozen archive. They compare each output against the native packs.

Current iPhone builds reject the retired `DIMPLE_RTX_DIR` setting. The Rust parser regression tests check the 32-file list, SHA-256 hashes, removal of stale exports and malformed packs using isolated fixtures. The test command uses synthetic inputs and leaves `$PACK` untouched.

## Replaying the integration tests

For the RTX test classes in SwingScopeTests, [fixtures::prepare](../rust/lead/src/venue/rtx_pack/fixtures.rs) accepts an archive root, a new private output directory and a Boolean for including private phone references. Keep the output outside version control. With the archived fixtures already present, the following links them to the simulator tests.

~~~sh
ln -s "$WORK/fixtures" iOS/Tests/.rtx-replay
~~~

The shared encoder was fitted on 21,060 exposures from training groups only. The development check uses Driver, 5 hybrid, 7 iron and PW from 16 attempts across three positions. Four attempts per club include strikes, practice swings and whiffs. It supplies a seated-ball center from the joint model and aligned contact windows. Only after inference does it inject reference launch to exercise persistence and flight selection. The phone check uses previously reviewed movies and supplies the midpoint of the observed contact bracket. It measures delivery availability at known impact. Neither check establishes end-to-end detection, metric accuracy, fresh holdout performance or sustained device frame rate.
