# Comparing camera models in Dimple

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

The production default remains the general RGB detector, current spin estimator and bundled regulation profile. A separate set of **off-by-default** switches compares new components on the same movies. The study uses the normal iOS tracking and projection code. An accepted result can change a game score in an explicitly enabled build. Use replay first.

## What to compare

- **Angled camera networks** runs the [paired grayscale detector and precision refiner](DUAL-BALL.md) on automatic regulation clips. The 464 × 192 crop is anchored to the observed ball. Each clip gets its own background. The ordinary Swift tracker and physical launch fit still need at least five points. Steep shots can leave the crop too early. On abstention the entire ordinary analysis runs, with driver recovery still available. No detections or rotation patches cross between passes. This comparison excludes the desktop impact-window regression forests.
- **Club-based spin** uses the [motion-rate forest and delivery plane](DELIVERY-CALIBRATION.md) only for an accepted regulation spin estimate and reliable pre-impact club track. A right-handed motion silhouette on either side of impact estimates horizontal strike offset. A missing offset gives a labeled plane-only axis. The silhouette is a proxy for contact location and differs from a full pose fit. Rejected club reads retain the original estimate. Optical matches, marked-ball abstentions, movement checks and unscored clips keep their existing rules.
- **Virtual range flight profile** uses the five-target [aerodynamic refit](FLIGHT-CALIBRATION.md) for the still-air flight and sends the same coefficients to the game. The control uses the profile packaged with the installed build. Comparing to generic physics constants would overstate the effect of replacing a calibrated profile. A saved profile version identifies which calculation supplied the stored trajectory.
- **Full swing → Clips → crosshair** lets a player inspect the two camera-specific network pairs without a score. A marked 1080p240 take with a verified clock is required. Find impact, check the window and step through the yellow candidates. Every display point uses the original sensor axes and video orientation. The separate [portrait analysis and manual correction](PORTRAIT-TRAINING.md) keep their own models and results.

Controls appear in the regulation ball settings for a live camera when private assets are present. The three switches apply to new automatic 240 fps landscape captures. Foam remains on its own club-based scoring path. A new installation or a legacy shot has no experimental setting.

## Local build and replay

Use macOS, Xcode, stable Rust, LibTorch 2.10, the [iOS setup](../iOS/README.md) and the vision environment. The source tree excludes model files, calibrated coefficients and camera data. Supply authorized frozen checkpoints for both stations, the private club model, the standard detector and spin assets and a separately calibrated control profile. The [archival exporter](../rust/vision/src/coreml/camera.rs) verifies both frozen pairs and uses native Core ML. To reproduce the dated study, stage the four verified files in a fresh private study directory. Build the spin forest using only dates earlier than the evaluation and any predefined exclusions. For example, from the repository root with a fresh output directory:

```sh
cargo test --locked --manifest-path rust/vision/Cargo.toml --lib camera_station_and_immutable_pair
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- \
  export-study-spin private/history.csv 2026-12-14 private/study/StudySpin.json
cargo run --locked --manifest-path rust/ios-tools/Cargo.toml -- \
  export-study-flight private/air-study/summary.json private/study/StudyFlight.json
bash iOS/Tools/build-study-replay.sh
R=private/study-replay
mkdir -p "$R/Fixtures" "$R/Experimental"
cp iOS/Fixtures/{BallNet.bin,DenseBall.bin,PrecisionNet.bin,SpinModels.json,FlightProfile.json} "$R/Fixtures/"
cp private/club-lab/Delivery.bin private/study/{Horizontal,Portrait}{DenseBall,PrecisionNet}.bin private/study/Study{Spin,Flight}.json "$R/Experimental/"
"$R/replay" < private/inputs.jsonl > private/predictions.jsonl
```

Each input line contains a string `id`, a `movie` path, a `club` string selected at capture, and the saved `calibration` object. Use automatic 1080p240 regulation clips with the usual post-roll. Strip reference fields before inference. The replay expects the calibrated control profile to be present. Compare the returned control and candidate records by ID. Each includes the original spin, any accepted alternate, and four possible landings holding launch fixed. An absent landing remains a no-read. The replay reuses its complete control pass after a specialist abstention. Its elapsed times include diagnostic club work and are unsuitable for device performance claims.

For an app build include `SWINGSCOPE_EXPERIMENTS=YES`, `CLUB_MODEL_DIR`, `DIMPLE_STUDY=YES` and `DIMPLE_STUDY_DIR` as Xcode build settings. Use absolute paths for both directories. Include `PORTRAIT_MODEL_DIR` to preserve the separate portrait review. Removing the study switch also removes all six study assets on incremental builds. No weights belong in source control. Run `bash ci/run.sh` and the [iOS tests](../iOS/README.md#interpretation-and-tests). Optional simulator parity tests can read a private `Library/Caches/StudyReplay-v2/cases.json` array and matching numeric-ID movies. For v2, compute expected carry with `flight(launch, { aero: coefficients }).carry` from `course/engine/flight.js` using the frozen launch, selected spin and study profile. Keep the original detector and spin expectations. Old v1 carry values came from the retired integrator. See [the test schema](../iOS/Tests/StudyPipelineTests.swift). Do not include those clips in an app bundle.

## Synthetic launch check

In the fixed [v1 benchmark](LAUNCH-BENCHMARK.md), both initial detector passes saw the same calibrated bursts with the same native tracker and solver. Up to 25 frames were used. Repeating each original pixel in a 2 × 2 block provides the expected 1080p input for the study downsampler. The fallback takes the regular pass only on abstention. All three sets of predictions were frozen before test scoring. This comparison omits the final BallNet fallback, driver recovery, live placement and capture.

| Initial detector | Core passes / 1,200 | Core no-reads | Stress passes / 300 | Foam passes / 300 | Whiff false launches / 200 |
|---|---:|---:|---:|---:|---:|
| Standard | 1,042 | 6 | 131 | 288 | 0 |
| Angled study | 444 | 384 | 51 | 288 | 0 |
| Study with standard fallback | 777 | 2 | 100 | 288 | 0 |

The study with fallback gained 26 and lost 291 core passes against standard, a difference of −22.08 percentage points (paired 95% interval −24.59 to −19.58). Its core 90th-percentile errors were 8.86 mph, 3.93° elevation and 1.54° direction, versus 3.17 mph, 0.85° and 0.29°. The foam predictions are shared. These results support leaving the current detector enabled. A lower abstention rate can conceal additional incorrect readings.

Join reference data after freezing predictions. Count every attempt, every unmatched clip and every missing result. Compare first landings on the intersection of scored shots. Report original camera settings separately from any reconstructed setup and independently check row timing before a new paired session.
