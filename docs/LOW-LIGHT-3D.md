# Low-light ball observations and 3D velocity

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

This offline experiment fits two pixel detectors for the first 100 ms of flight and a small correction to the velocity estimated by Dimple's Swift solver. It leaves the installed models, calibration checks, trigger, club and body reconstruction, and gameplay unchanged. The experiment assumes the resting ball, camera, ground orientation, target and approximate event time are known.

## Data boundary

- The fitting code accepts a fixed inventory of numbered simulations. It has no input for movies, tracer paths, marked frames or arbitrary training folders. The local optical simulation has no player model. It produces short exposures of a 42.67 mm ball with motion blur, clutter, illumination variation and noise.
- Each training launch has one sampled velocity and a short second-order path under gravity, drag and lift. A camera projects five samples per exposure. This is an approximation for the first 100 ms. Indoor impacts, full-flight prediction, real anatomy and whole-body occlusion are outside this simulation.
- The scene check uses the [coupled reference](OMNI-FULL-SCENE.md) only for development. It requires matching hashes of the rig, venue assets and original divot render. It reads the 27 consecutive integer samples from tick 322 through 348 in each of three Fairway cameras, including 24 samples after the nominal strike. Behind is rotated to native coordinates once. Other venues lack this sequence. The 30 fps review, held images, subframe duplicates and original procedural pilot are excluded.
- The observation model gets pre-impact and current luma. Small changes of either polarity provide candidates. Extra Trees classifiers score each candidate. Regressors refine the centre and diameter. The daylight model and the mixed model see matched launches. The mixed model varies illumination between full, quarter and one-sixteenth light. A fixed selector uses the 98th percentile of the first image, choosing the daylight model at 150 luma codes or above. It never reads an exposure label.
- Swift receives only the calibrated mount and timed, scored pixel observations. It fits a short 3D flight and can return a tentative track or no fit. A separate ridge regression estimates a correction to forward, right and up velocity. The magnitude cannot exceed 5% of speed or 1.25 m/s, whichever is smaller. This experimental estimate never promotes an uncertain track. Its inputs are the solver output and the supplied camera geometry. It cannot alter the original points.
- All views, exposures and related samples stay in the same split. Training uses 240 optical families and 240 separate families for fitting the velocity residual. Development uses 48 new launches and 12 stationary controls, with the original seven-iron reference as one additional family. Each light uses the same 48 launches. These synthetic checks are separate from the [four-panel launch benchmark](LAUNCH-BENCHMARK.md). No sealed evaluation is run.

## Replay the frozen results

The paired v2 archive predates the Lead horizontal 1× Main configuration. Keep its 960 × 540 study raster and historical camera basis for reproducibility. The retired detector fit and prediction commands stay disabled. Rust rebuilds the split inventory, scores the frozen observations and generates a fresh visibility comparison and self-contained report. It does not deserialize the archived joblib weights.

To study a fresh fit separately, the offline [Rust archive library](../rust/lead/src/venue/flight_study/archive.rs) provides `reproduce_archived(scenes, frames, binary, out)`. Pass the coupled release, the original render directory, the historical AirborneTrack bridge and an unused output directory. The library generates its own fixed training families and writes the two forests to `observations.json`. It records hashes of the solver, source, inventory, forests and velocity model before reading the development images. It then writes predictions and a receipt before saving labels. Use the scoring and report commands below with this new directory as RUN. Record refit results separately from the historical tables. Changes in pixel rounding and tree split decisions can affect the counts.

Install Rust and the native OpenUSD `usdcat` executable. Set SCENES to the original coupled release, FRAMES to the directory of unmodified divot and mats captures, RUN to the original paired v2 run and WORK to a new private directory. RUN must contain predictions.json, predictions.jsonl, labels.jsonl and release.json. Keep all private inputs and outputs outside source control. Run these commands from the repository root.

```sh
mkdir "$WORK"
cargo build --locked --release --manifest-path rust/lead/Cargo.toml
lead=rust/lead/target/release/lead
"$lead" flight-study inventory "$WORK/inventory"
"$lead" measurement-splits "$WORK/inventory/inventory.jsonl" --three-views
"$lead" flight-score "$RUN" "$WORK/score.json"
"$lead" venue-visibility "$SCENES" "$FRAMES" "$WORK/visibility.json"
"$lead" flight-report "$SCENES" "$FRAMES" "$RUN" "$WORK/visibility.json" "$WORK/index.html"
```

Open index.html locally. The report includes nine representative images and the score tables. The scorer verifies the saved prediction digest and checks all expected attempts before summarizing the results by camera, light and model. The 16-sample comparison truncates the same observations to 66.7 ms. It measures only the effect of duration. It does not reproduce a live camera mode.

The historical native control used AirborneTrack from build 122140. To rebuild its Swift bridge for a separate diagnostic, use macOS with Xcode and the exact three original files.

```sh
mkdir -p "$WORK/core"
for src in Calibration SwingSpace AirborneTrack
do
  git show "b000c47f714a24d08542d0f63b5ca5dfd60f7c48:iOS/Core/$src.swift" > "$WORK/core/$src.swift"
done
bash iOS/Tools/flight-observations.sh "$WORK/core" "$WORK/airborne"
```

## Development results

The paired run fitted the velocity correction on 536 successful or tentative fits among 720 camera views. The table shows resolved tracks among 144 launch views for each condition. A resolved track passes the solver's own uncertainty check. It can still be wrong.

| Illumination | Daylight training | Mixed training | Auto, 67 ms | Auto, 100 ms |
| --- | ---: | ---: | ---: | ---: |
| Daylight | 82 | 78 | 54 | 82 |
| Quarter light | 18 | 75 | 47 | 75 |
| One-sixteenth light | 0 | 59 | 36 | 59 |
| Fully lit ball on quarter-lit background | 98 | 100 | 65 | 100 |

At quarter light the automatic 100 ms run resolved 31/48 Behind, 24/48 Trail and 20/48 Lead. It returned 35 tentative and 34 missing tracks across these views. No stationary control resolved in any light, with 36 control views per condition. On the same 75 resolved tracks, mean absolute speed error changed from 0.413 to 0.344 mph. Elevation error increased from 0.182° to 0.192° and direction from 0.105° to 0.106°. Keep the velocity correction offline.

On the single unmodified Fairway shot, automatic selection located the ball within two pixels on 24/24 in-frame Behind, 24/24 Trail and 8/8 Lead post-impact positions. Under one-sixteenth light that fell to 21/24, 22/24 and 5/8. The Lead detector proposed 12 points, including false candidates after the ball left the frame. A resolved fit alone does not establish clean tracking.

## Visibility downrange

The separate visibility study samples known projected locations through 1.1 s from Behind. It measures contrast only. In the original outdoor views with simulated sensor noise, uniform dimming reduced distinguishable positions from 32/66 to 19/66. In a second, controlled comparison, a shaded sphere follows the same projected path over the pre-swing background. With simulated daylight it stands out in 45/66 samples, with uniform quarter light in 33/66 and with only the background dimmed in 62/66. This assumes the ball stays lit as it travels. It does not establish tracking over the full flight.

For portable validation, run `cargo test --locked --manifest-path rust/lead/Cargo.toml --lib -- venue::flight_study venue::visibility`. For private validation use `--release` and add `--ignored` after the separator. Set `LEAD_PACKAGE` to the parent of Release, `LEAD_ROOM_FRAMES` to FRAMES, `LEAD_VENUE_VISIBILITY` to the original visibility.json, `LEAD_PAIRED` to the expansion archive containing Baseline, Model and Field, and `LEAD_FIELD_STUDY` to the original recording visit. Use a new measured camera study with independent shots before making phone accuracy claims.
