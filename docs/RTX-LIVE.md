# Omniverse camera models in Dimple

The private iPhone build enables the new camera models by default. In **Position**, switch off **Omniverse camera · Experimental** before starting a session to use the previous camera path. Without a staged pack that switch is hidden. Saved shots retain the estimates selected at capture.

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

## Private build

Start with the [iPhone build prerequisites](../iOS/README.md), including the correct Unity player and original models. Use a frozen [three-position refit archive](RTX-REFIT.md) and the project Python environment with PyTorch, OpenCV and coremltools on macOS. Set ARCHIVE to the archive root, WORK to an empty private output directory and PACK to a new directory outside the checkout. Keep exports and camera recordings private.

~~~sh
python -m vision.rtx_joint "$ARCHIVE" "$WORK/joint" train
python -m vision.rtx_joint "$ARCHIVE" "$WORK/joint" export
python -m vision.rtx_joint "$ARCHIVE" "$WORK/joint" dev
python -m vision.rtx_ball_export "$ARCHIVE" "$PACK"
python -m vision.rtx_full_export "$ARCHIVE" "$PACK"
python -m vision.rtx_measurement_export "$ARCHIVE" "$PACK"
python -m vision.rtx_trigger_export "$ARCHIVE" "$PACK"
cp "$WORK/joint/joint.bin" "$PACK/joint.bin"
cp "$ARCHIVE/shared/model.json" "$PACK/SharedImpact.json"
python3 iOS/Tools/stage_rtx.py --seal "$PACK"
~~~

Pass DIMPLE_RTX_DIR="$PACK" to xcodebuild along with the existing private build settings. Staging checks the exact 32-file list and its SHA-256 hashes. An absent directory setting removes stale exports. A specified, malformed pack fails the build. Keep the original models bundled to allow rollback.

## Replaying the integration tests

Run the RTX test classes in SwingScopeTests. With local research data, use the following optional simulator fixture step before running RTXCameraTests. Omit --phone to skip references to private phone movies. The output directory must be new and should remain outside version control.

~~~sh
python -m vision.rtx_replay_fixtures "$ARCHIVE" "$WORK/fixtures" --phone
ln -s "$WORK/fixtures" iOS/Tests/.rtx-replay
~~~

The shared encoder was fitted on 21,060 exposures from training groups only. The development check uses Driver, 5 hybrid, 7 iron and PW from 16 attempts across three positions. Four attempts per club include strikes, practice swings and whiffs. It supplies a seated-ball center from the joint model and aligned contact windows. Only after inference does it inject reference launch to exercise persistence and flight selection. The phone check uses previously reviewed movies and supplies the midpoint of the observed contact bracket. It measures delivery availability at known impact. Neither check establishes end-to-end detection, metric accuracy, fresh holdout performance or sustained device frame rate.
