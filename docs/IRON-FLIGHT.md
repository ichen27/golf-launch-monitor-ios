# Seven-iron flight in Dimple

The seven-iron build can use the shared model for flight in Shot Lab, Range and course play. Open **Impact → Compare impact estimates** to see which readings controlled the shot. The camera supplies ball speed, elevation and direction. The flight solver receives those three original values and one saved spin rate and signed axis. Contact location, club speed and dynamic loft describe the same estimated delivery. The original measurements stay in the shot for comparison.

## How selection works

1. Require a playable regulation 7 iron with an estimated spin reading and a matching still-air flight. Preserve optical spin, optical-only sessions, unscored shots, review clips, foam, slow shutters, demos, the optional Trail study and other clubs. Portrait's supplemental optical check remains separate from the primary spin reading.
2. Use the [shared model](SHARED-IMPACT.md) to reconstruct delivery from the supported camera fields. Preserve missing, inferred and projected input masks. Trail can substitute an edge-based speed estimate and refine strike coordinates using the club silhouette before and after impact. Either axis can be missing. The moving edge and launch-conditioned estimates cannot establish the exact contact patch.
3. For Trail and Behind, use a bounded weighted median of earlier seven-iron deliveries to refine speed, loft and height between the delivery and correction networks. The original contact function supplies the network's expected inputs. Replace its **change** from centered contact with the [finite-contact solver's](../vision/compliant_strike.mjs) change in back and side spin. This keeps center spin unchanged. Reject unsupported face locations, implausible deliveries and failed projections.
4. Behind requires an independently supported club track. For launch-only Behind, a short five-frame approach may produce a separate motion comparison. It cannot change play. Lead uses the v2 model with projected edge tags. It does not apply the other cameras' face calibration. Close Trail remains comparison-only.
5. The new projection and `sharedImpact.selected` are saved together. Playback checks the matching launch and uses the frozen estimate, even when the club note changes or private models are removed. `sharedImpact.candidate` keeps the base network prediction. `motionReview` records an optional Behind comparison. No selection means the prior flight path continues. Previously recorded games keep their launches and trajectories.

The shared network and spin correction weights are unchanged. The finite-contact profile is fixed at friction 0.32, shear ratio 0.035, shear damping 0.65 and loss scale 0.75. These choices are experimental. The model does not cover severe heel, toe or hosel strikes outside the physical face domain.

## Build and replay

Follow the [native app build guide](../iOS/README.md). Supply the v2 `DIMPLE_SHARED_IMPACT` export and camera packs. Generate the separate, private calibration after checking the [replay inventory](IRON-REPLAY.md).

```sh
python -m vision.iron_calibration "$REPLAY" "$MODEL_DIR/IronCalibration.json"
npm ci --prefix course
node course/engine/build-native.js
node --test tests/compliant_strike.test.mjs
bash iOS/Tools/check-horizontal.sh
```

Set `DIMPLE_IRON_CALIBRATION` to the absolute path of this JSON in the Xcode build. This enables selection in the three primary views. Omit it to restore comparison-only behavior in the next build. Staging validates both private files and removes stale exports. Keep the profile private. Its rows summarize historical delivery and launch, without spin, identifiers or videos.

For a private simulator reproduction, place a JSON array at `private/iron-flight/streams.json`. Each entry needs a unique `id`, `view` of `trail` or `behind`, absolute movie path in `file`, and saved `capture` metadata. Trail also needs the original `calibration`. Behind reads the adjacent `capture.json` and copies the movie to a disposable simulator directory. Use automatic regulation seven-iron clips at 240 fps. Keep the independent reference file separate. Run `SwingScopeTests/IronMovieReplayTests` with both model settings. Archive `results.json` before repeating. The test refuses to overwrite a result and skips when no manifest is present.

To compare saved session shots to a fresh monitor roster, run [the shared scorer](SHARED-VALIDATION.md) with `--flight --details`. Keep all attempts, including missing launches. Compare launch controls, end-to-end phone replay and research poses separately.

## Development replay

The in-app simulator test reanalyzed 26 original phone movies from two previously reviewed sessions. They come from 54 monitor seven irons. Twelve had no matched clip and 16 had different club selections. Camera alignment came from the recordings. Earlier desktop work instead used adjusted research poses. Its error numbers describe a different comparison. The results here use the same launch on both sides for each shot. All changes are offline estimates. No physical device run or fresh session is included.

| View | Playable / clips | Selected shared flights | Spin MAE, rpm | Axis MAE, degrees |
| --- | ---: | ---: | ---: | ---: |
| Trail | 20 / 22 | 13 | 1,612 → 1,326 | 11.41 → 10.32 |
| Behind | 4 / 4 | 0 | 644 → 644 | 7.28 → 7.28 |
| Lead | 0 / 0 | — | — | — |
| Combined | 24 / 26 | 13 | 1,450 → 1,213 | 10.72 → 9.81 |

The simulator saved 13 shared estimates and kept 11 camera estimates. Two clips lacked a reliable flight in both versions. Eight spin estimates moved closer, five moved farther away. Joint success within 300 rpm and 5° remained 2/24. Spin bias moved from +128 to −620 rpm. The 95th percentile of absolute error remained 4,027 rpm. A descriptive paired shot bootstrap interval for the mean reduction spans −131 to +606 rpm. Two familiar visits cannot establish generalization.

| Delivery field | Paired MAE before → after | Matched | New MAE across all available estimates |
| --- | ---: | ---: | ---: |
| Club speed | 6.15 → 3.64 mph | 12 | 3.64 mph on 12 |
| Dynamic loft | 2.06 → 2.43° | 13 | 2.54° on 17 |
| Heel/toe | 9.94 → 9.87 mm | 5 | 11.01 mm on 16 |
| Low/high | 7.32 → 7.32 mm | 4 | 7.04 mm on 16 |

Trail supplied 16 extra speed estimates, four horizontal refinements and zero accepted vertical refinements on this simulator run. The returned heights remain inferred. The four matched height results all came from Behind. No direct strike photos were available. The guard for launch-only Behind was added after an exploratory comparison using earlier delivery exports worsened spin on this small group. Count this entire replay as development. Keep the calibration build experimental pending new synchronized monitor readings and independently photographed contact marks across all three positions.
