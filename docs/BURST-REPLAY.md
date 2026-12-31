# Calibrated short-flight replay

This offline experiment asks which information a single high-speed rear view can recover. The image pipeline and flight transfer run in Rust. FFmpeg and ffprobe decode native movies. See the [phone checks](PHONE-ACCURACY.md) for how individual methods are used in the app. [Synthetic scorecard](../examples/benchmark/contrast.json) · [Launch benchmark](LAUNCH-BENCHMARK.md) · [Earlier spin study](RESEARCH.md#spin-transfer-experiment)

## What to measure

A ball center in one frame provides a ray. Depth requires another constraint. For a stationary regulation ball, the tangent rays to the outline form a cone. The sine of its half-angle equals ball radius divided by distance. Multiply the center ray by that distance and project onto gravity to estimate lens height above the tee. The estimate is sensitive to bloom, occlusion and the lens model. The outline alone cannot distinguish a higher tee from a lower camera.

For a level physical screen edge, intersect the two rays with any horizontal plane below the camera. The difference is parallel to the edge. This recovers the heading perpendicular to the edge even when the hem sits above the floor. The screen must be square to the intended target. Marking a sloped curtain, the projected graphic or a misaligned mat changes the answer. This method needs no constant yaw correction.

Each row has its own exposure time. Use frame time plus signed readout times the fractional row displacement from image center. Readout is the scan duration across the sensor. Exposure duration controls motion blur. Frame frequency alone does not determine either value. Measure readout for the selected phone, orientation and camera mode. Keep original timestamps across dropped frames.

## Reproduce the system comparison

Use stable Rust and Cargo. With a clean, unpacked development directory from [launch v1](LAUNCH-BENCHMARK.md) and the foam-aware baseline predictions from the [temporal release](TEMPORAL.md), run

```sh
cargo test --locked --release --manifest-path rust/lead/Cargo.toml --lib spin_evidence::contrast::
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- contrast-benchmark private/dev dev private/contrast.json --workers 2 --baseline private/dev-round/baseline.json
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- benchmark-score dev examples/benchmark/dev-answers.json private/contrast.combined.json --baseline private/dev-round/baseline.json
```

Omit the baseline flag to run the new tracker alone. The standalone output includes per-clip track length, elapsed worker seconds and fit residual. Each input and the calibration manifest are verified before inference. Score frozen submissions only after predictions are saved. Keep test answers with the evaluator.

The new tracker uses frame differences, a perspective search over start times and depth rates, then robust fitting to the center trajectory. It allows a bright ball to become a dark silhouette. It needs a bright, fast departure and at least five linked points. A simulation uses the supplied camera, an early white-ball search for tee height, the first three frames for background and frames 6 through 23 when present. It has no physical screen to align. The tracker has no learned weights. The fallback keeps every returned baseline estimate and only tries the new solver on missed regulation shots. Choose the fallback on development, where core passes went from 223 to 224 of 240 with zero false launches. The standalone method passed 101.

| Held-out system | Core / 1,200 | Stress / 300 | Foam / 300 | False / 200 |
|---|---:|---:|---:|---:|
| Temporal baseline with supplied timing | 1,141 (6) | 258 (0) | 298 (1) | 0 |
| Same tracks with zero readout | 735 (5) | 209 (0) | 235 (1) | 0 |
| Same tracks with 4 ms readout | 768 (8) | 211 (2) | 256 (1) | 0 |
| Contrast only | 540 (465) | 61 (177) | 35 (180) | 0 |
| Regulation fallback | 1,143 (2) | 258 (0) | 298 (1) | 0 |

Parentheses count missed readings. A pass requires all three errors within 3 mph and 1.5° on each angle. Two of the four recovered core launches passed. Core speed MAE on returned readings **rose** from 0.672 to 0.721 mph. The paired interval for the pass-rate change spans 0 to 0.42 percentage points. The standalone method passed 403/600 white-ball core shots and 0/120 red. Keep the neural tracker for general use. The fallback needs further qualification.

For the timing rows, replay each frozen temporal cache record with [the Rust temporal solver](../rust/vision/src/trajectory/temporal/predict.rs) with the foam option enabled after changing only `setup["camera"]["readout"]` to 0 or 0.004 seconds. The synthetic cameras span approximately 0.30 to 4.15 ms. Using one constant across them damaged accuracy. The previous detector, model hashes and baseline training are in the [frozen protocol](../examples/temporal/PROTOCOL.md). Inference used Python 3.13 on an M4 CPU, three workers for timing and four for contrast. Contrast median and 95th percentile per clip including file checks and decoding were 115 and 179 ms. These are desktop timings.

## Local phone replay

Run `cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- burst-replay private/swing.mov private/setup.json`. Use a stationary 1920 × 1080 BGR-compatible landscape recording at 240 fps, a white regulation ball with a visible outline and a physical level screen hem. The JSON object contains

- `times` in seconds, one presentation timestamp per decoded frame, and `start`, a zero-based index close to impact. The window needs 90 earlier frames and 18 from the start.
- `ball` as a center pair and `screen` as two approximate endpoint pairs from left to right, at least 100 pixels apart. Supply both in 960 × 540 analysis coordinates. Optionally give `crop` as left, top, right and bottom.
- `focal` in analysis pixels, signed `readout` in seconds, optional radial coefficient `k1`, and `height_above_tee` in meters.
- `rotation` as a 3 × 3 matrix. Rows are approximate target direction, right and gravity-up in camera coordinates (image right, image up, optical forward). Use the phone's gravity vector. The edge fit replaces the initial heading and the ball fit replaces height.

The CLI samples the stationary ball at offsets −90, −60 and −30, constructs the background from offsets −9 through −7 and links the following burst from offset zero. It returns mph, elevation and direction in degrees, impact time in seconds and median absolute pixel residual, or null for a missed track. Treat any calibration failure as a no-read. It needs an existing trigger and cannot recover swings outside recorded footage.

## Spin and flight

[`BurstSpin`](../rust/lead/src/spin_evidence/burst.rs) accepts earlier primary launch and delivery records with spin magnitude and signed axis labels. Its rate model uses launch, relative direction and motion-plane geometry. Club speed is present in the six-column input for compatibility and does not directly enter that rate fit. When delivery is missing, it takes the median of three absolute-loss boosted estimates and two forests trained on spin components with simulated input noise. The axis comes from the launch and club motion plane. The estimate blends the current delivery with prior valid readings. With fewer than four earlier readings its initial assumptions are −3° attack and zero path. Restart the history across unrelated sessions. Off-center strikes, changing swing tendencies and poorly constrained club motion can produce large errors. This does not measure ball rotation.

[FlightTransfer](../rust/lead/src/transfer.rs) starts with a still-air flight simulation and fits kernel regressions for airborne residuals and rollout. Learn the physics coefficients on earlier dates only. Fit the model to primary measurements with matching conventions. The target is agreement with a reference simulator. Real grass, slopes, hazards and outdoor landings need independent validation.

```rust
use lead::spin_evidence::burst::BurstSpin;

// Launch includes ball speed, elevation and heading. The six-column training
// rows append club speed, attack and path. Labels contain rpm and signed axis.
let prior = BurstSpin::fit(&launch3, &spin3, &delivery6, &spin6)?;
// Use NaN in the club row for a missing track. Start a fresh session per call.
let spin = prior.predict(&phone_launch3, &phone_club3)?;
```

The Rust API takes training and replay launches in mph, elevation and direction in degrees, rpm and axis in degrees. Use the eight target fields in `lead::transfer::TARGETS` order and fit the five aerodynamic coefficients on the earlier dates only.

```rust
let mut model = lead::transfer::FlightTransfer::new(coefficients)?;
model.fit(&train_x, &train_y)?;
let flight = model.predict(&phone_launches)?;
```

Keep private data and fitted models local. Preserve no-reads separately and report matched coverage before filtering incomplete fields. A new recording day and multiple camera placements are essential before making any deployment decision.
