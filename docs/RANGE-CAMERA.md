# Inspect a seven-iron delivery from a phone camera

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

This development study holds one [neutral golfer and swing](SWING-AXIS.md) fixed in a synthetic practice bay. Five daylight presets and four shutter settings give 20 views of the same strike. Use the inspector to see when the face obscures the ball, when the club blurs and whether a projected position lines up with the image. The 20 variations share one motion and belong in the same dataset split.

## Make a private study

Build `lead` with a current stable Rust toolchain. Put the binary, FFmpeg with libx264, ffprobe and native OpenUSD `usdcat` on PATH. Use a private scratch directory outside the checkout. The paired review requires the original development camera framing and an orange ball. See [swing setup](SWING-AXIS.md) and [camera reconstruction](OMNI-DEVICE.md). Set CASE to the authorized development directory and RUN to the study root.

```sh
umask 077
cargo build --locked --release --manifest-path rust/lead/Cargo.toml
mkdir -p "$RUN"
lead omni-device "$CASE" > "$RUN/phone.json"
```

The archived generator remains available under [`lead::video_club::matched`](../rust/lead/src/video_club/matched.rs) for offline regression. Existing studies can skip straight to the comparison. To rebuild from a checked synthetic input package, use the following library functions.

1. `range::plan_for` takes the device report and retains only the camera and shutter parameters needed for rendering. Save its result as plan.json in the study root and beside the original shot.json, animated/Iron.usdc, assets/blue_R.usdc and assets/7i_R.usdc.
2. `venue::prepare` takes the [map directory](../examples/omniverse/fidelity/maps/SOURCES.md) and optional HDR, grass and normal overrides. It limits the panorama's bright peaks so the movable sun casts the main hard shadow. `stage::export(input, scene, false)` authors a relocatable Range.usdc in metres. Select Camera for the reconstructed view, Overview for the golfer and the daylight variant on /World to switch lights.
3. `capture::landscape` uses a local Kit service on an RTX host. Pass only synthetic inputs to the renderer. The development capture used Isaac Sim 6.0.1 at scale 2 with six samples per pixel for probes and four for production. A separate overview under sun samples every fourth pose at 60 Hz for 30 Hz playback. A new render can differ from the archived plates.
4. `range::acquire` verifies the capture against plan.json, then integrates the decoded sharp frames for each lighting preset. `labels::export` writes the pose tables to answers using the same animation and equipment. `labels::review` produces the overlay from the baseline sun clip. Keep reference labels and video overlays separate from the estimator inputs.

For an existing archive with conditions, answers and plan.json, write the comparison and gallery to fresh directories.

```sh
lead range-reference "$CASE" "$RUN/conditions" "$RUN/comparison" --hero sun-baseline
lead range-review "$RUN" "$RUN/Review"
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib video_club::matched::
```

Keep the review private. The paired video includes a crop of the original recording. Place an overview named Range.jpg and a separately checked synthetic download named Study.zip in Review for those two links. Open Review/index.html and select a time before comparing settings. The preview uses JPEG strips decoded from each movie. Use the original clips for measurements. Grid.jpg compares the 20 decoded strike frames and gives the visible orange area as a percentage of each resting area.

## How to read the outputs

- Each condition contains 25 frames at 240 Hz covering 50 ms on either side of contact. At scale 2, the renderer reduces each 1920 × 1080 sharp image to the 960 × 540 analysis raster with a 2 × 2 box average. The manifest records the requested camera, light, shot, sample time and image statistics.
- The original renderer needed two updates per sample to avoid a one-step lag between the body and club. Rust composes the skinned body, club and ball at one frozen time for each Kit still. Inspect the glove alignment in the probe. Before integrating a light, the camera pass also checks the orange centre at setup and five frames after impact across all eight sharp times. More than two pixels of disagreement or a missing checkpoint stops the export. This catches stale transforms without assuming a visible orange centre during occlusion.
- Eight sharp times per frame span twice the recorded exposure. Short, baseline and long average the middle two, middle four and all eight bins. Rolling uses the baseline duration and moves each row's exposure centre from top to bottom over one exposure period. Weights sum to one. This isolates blur at fixed gain-normalized brightness. Actual sensor readout, tone response, residual distortion and noise remain uncertain. This experiment assumes zero lens distortion, gamma 2.2 and the same seeded noise field across shutter modes for each light. H.264 encoding adds a second source of variation.
- answers/labels.csv gives nominal frame-centre geometry. answers/samples.csv includes every shared exposure sample. The world origin is on the mat below the resting ball. Read metadata.json for signs, units, pixel convention and club landmarks. Projected centres may be hidden, blurred or outside the image. For rolling readout use the exposure weights for each row. A centre marker alone does not describe a streak.
- The ball has a 42.67 mm diameter. Launch velocity is supplied to the animation and the short flight uses gravity. Spin, compression, turf impact, lift and drag are unmodeled. A launch specified at contact does not measure the player's strike.
- comparison/metrics.csv measures the visible orange region with a shared rule. Blanks mean insufficient evidence. Diameter is the diameter of a circle with that area. Thresholds, shading, occlusion and compression change it. Report setup and flight counts alongside the measurements. The phone clock uses the app's estimated impact and the nearest presentation time. Different swings, surfaces and lighting limit interpretation to camera and appearance checks.
- Keep the clean clips separate from labels, overlays and the real reference. Any test of training benefit needs new independent phone recordings and matched evaluation with and without the synthetic data.

See the [portrait range study](MATCHED-RANGE.md) to compare four fitted outdoor views against phone recordings.
