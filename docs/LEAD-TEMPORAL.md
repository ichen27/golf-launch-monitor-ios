# Lead Ultra Wide observation model

> **Historical 0.5× study.** Use [Lead Main](LEAD-MAIN.md) for new captures, generation and fitting. Reproduce this study at [the archived revision](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/176896f90815bb9222203a8adfaeb4d6b4e931ce).

[Training coverage and held-out results](LEAD-RESULTS.md) · [First session on iPhone](FIELD-LIVE-3D.md#first-session-with-the-ultra-wide-camera)

This experimental Play mode uses the physical 0.5× camera during the swing. It expects a fixed phone and a stationary regulation ball. It measures the approaching club in the image and fits the departing ball in 3D. The club track alone cannot establish face angle, impact location or physical clubhead speed. A missing ball launch remains a no-read.

## What the model sees

1. The capture code supplies full-range 960 × 540 luma, the address center and apparent diameter, and frame times relative to the departure trigger. The expected window runs from 50 ms before the trigger through 100 ms after it. The trigger selects the window. The network has no time-index input. The renders use a rightward target. If the measured heading projects left, inference reflects the image and address horizontally and restores the original sensor coordinates on output.
2. [LeadTemporal.swift](../iOS/Core/LeadTemporal.swift) compares each image to an early frame and proposes connected regions with positive or negative intensity change. The temporal path adds dark thresholds to separate club and shaft, plus a faint threshold on quiet backgrounds. Crowded frames keep up to 128 regions ranked by their size and their change from the reference and adjacent images. The other positions retain their original thresholds.
3. Each proposal has 22 shape and contrast features and six measurements relative to the resting ball. Fifteen brightness probes sample along and across the line from the resting ball through the region. Five successive frames supply signed differences at those probes. The first and last available images repeat at a window edge.
4. A temporal convolution with 12 kernels spanning three frames learns motion patterns from the five-frame sequence. Three applications of the same kernels produce 36 features. These and the 28 spatial features feed two dense layers with 48 and 32 units. The outputs classify background, ball or club face and refine the ball center and diameter or projected club landmark.
5. Row timing corrects each observation. The tracker links a departing ball forward in time and an approaching club in reverse. The ball tracker measures the center of the moving streak within a window bounded by observed inter-frame travel. It retains the original center if contrast is too low or the correction is too large. Club observations on nearby edges of the same object are combined within a frame. The approach tracker allows an arc and favors smooth changes in velocity across consecutive observations. It retains measured samples only. The [3D flight solver](../iOS/Core/AirborneTrack.swift) uses the camera geometry and timestamps to estimate speed and launch angles. Unreliable fits can still fail the solver's physical checks.

The model runs on the two-dimensional camera images. The same [Swift bridge](../iOS/Tools/LeadTemporalBridge.swift) extracts the training features and replays exported weights. Only the trainer attaches the renderer's projected targets. The fit excludes tick zero, uses the approaching club before impact and supervises the ball during free flight. An in-frame projection can be occluded. Club supervision targets the nominal face landmark on a rigid mesh, with no independent measure of whether the landmark itself was visible.

## Private run

Follow the [environment policy](ENVIRONMENTS.md). Start with a new feature directory. Each cache must match the verified videos, detector and trainer. Keep the chosen export beside its original `fit.json`.

Use the Lead CLI with [native LibTorch](../rust/vision/README.md), FFmpeg and Xcode on macOS. Follow the [render instructions](LEAD-RTX.md). Set `data` to a fixed set of complete batch folders, each with its own manifest and unmarked video or NPZ images. Do not mix raw and encoded copies of one shot. Keep the training data, model and field files private.

```bash
run=$(mktemp -d)
bash iOS/Tools/lead-temporal.sh "$run/temporal"
bash iOS/Tools/flight-detector.sh "$run/original"
bash iOS/Tools/flight-observations.sh iOS/Core "$run/geometry"
lead lead-temporal-extract "$data" "$run/temporal" "$run/features"
cargo run --locked --release --manifest-path rust/vision/Cargo.toml --bin lead-temporal-fit -- "$data" "$run/temporal" "$run/features" \
  --epochs 35 --seed 5391 --output "$run/plain"
lead lead-temporal-score "$data" "$run/temporal" \
  "$run/plain/LeadTemporal.json" "$run/geometry" "$run/plain/dev" --assume-readout-ms 3
lead lead-temporal-score "$data" "$run/original" \
  "$original_weights" "$run/geometry" "$run/baseline-dev" --baseline --assume-readout-ms 3
```

`original_weights` points to a current coupled-only FlightDetector.json with its adjacent flight-detector-receipt.json. The trainer groups by simulated motion. Suffixes 0 and 1 train, 2 selects the checkpoint and 3 stays out of fitting and selection. Repeated venue, tee, camera and lighting variations keep the source's split. The golfer rig and motion family are shared, so this is a related-motion evaluation. The Home sofa can occlude projected landmarks. The trainer excludes that entire venue, including all its development rows, before fitting. Each complete source inventory passes the [split audit](MEASUREMENT-SPLITS.md) before fitting. Each replay checks the model, bridge and inventory hashes against the training receipt.

### Optional TrackMan weighting

Keep the reference file on the local training computer. Set `monitor` to the 24-shot raw export from the December 15, 2026 Eastern visit. The historical December 20 Lead captures are reserved for transfer diagnostics. The trainer rejects other dates and reads only `measurement.ballSpeed` (m/s), `launchAngle` and `launchDirection` (degrees) for the weighting calculation.

```bash
cargo run --locked --release --manifest-path rust/vision/Cargo.toml --bin lead-temporal-fit -- "$data" "$run/temporal" "$run/features" \
  --epochs 35 --seed 5391 --monitor "$monitor" --scale-jitter --output "$run/weighted"
lead lead-temporal-score "$data" "$run/temporal" \
  "$run/weighted/LeadTemporal.json" "$run/geometry" "$run/weighted/dev" --assume-readout-ms 3
```

The reference shots have no matching render. Their joint distribution influences the loss on **training** clips only. Each simulated launch receives its average Gaussian similarity to the raw measurements, using scales of 18 mph, 10° elevation and 5° direction. The factor is half the relative similarity plus 0.5, bounded to 0.75–1.5. Controls retain weight 1. Physics supplies the simulated motion and the corresponding projected labels. No monitor numbers enter inference. To isolate the weighting effect, include the same scale option in both arms.

The independent `--scale-jitter` option varies apparent magnification on roughly a third of training proposals. Widths, variances and target offsets change together. This is an approximate feature augmentation. It cannot reproduce the field of view, lens distortion or exposure behavior of a different camera.

## Interpreting a run

Freeze the candidate and baseline on development before using `--group test` with new output directories. Keep predictions, the freeze receipt, event-level outcomes and score summaries. The independent `exposure_group` and `lie` summaries separate shutter durations up to and including 0.5 ms from longer exposures, and a ball on the surface from any positive tee height. Launch errors use resolved strikes. Joint success counts every strike and requires speed within 3 mph and both angles within 1.5°. Every resolved control counts as a false launch. Ball localization uses a 2 px radius and club localization a 5 px radius against the row-time projections. Frame precision counts all linked observations. Recall counts projected in-frame targets in eligible exposure windows. These metrics include occlusions and exclude landmark visibility claims.

After selection, score Home with `--home-challenge` in a separate directory. It includes all motion suffixes, with a breakdown by source split. The venue is withheld but some motions are shared with training. A projection behind the sofa cannot establish visibility. Keep this occlusion diagnostic separate from the three-venue results.

For the primary replay, `--assume-readout-ms 3` applies the same nominal timing as the app. It also controls how the scorer recovers the frame from a detector timestamp. The target position stays at the actual exposure row. Omit this flag only for a separate diagnostic using the known synthetic timing. Each freeze receipt records the timing choice.

The renderer supplies a calibrated mount, rest and nominal event window. This replay does not test live detection, exposure stability or mount accuracy. Separate measurements on native 0.5× phone videos paired with a launch monitor are required. Preserve no-reads and failed setup attempts using the [field protocol](FIELD-LIVE-3D.md).

Set `DIMPLE_LEAD_TEMPORAL` to the selected private LeadTemporal.json during app staging. Keep a verified Main model configured for the other camera paths. Check the resulting bundle and detector fingerprint before a device run.
