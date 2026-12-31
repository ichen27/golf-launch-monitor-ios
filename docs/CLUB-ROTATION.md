# Can a phone see impact twist?

This offline study tests whether the change in a projected clubhead angle adds useful information to a frozen strike or spin estimate. It does not change capture, launch estimation, app scoring or model weights.

## What one edge can tell us

A ball launched from rest receives impulse equal to its mass times launch velocity. The club receives the opposite impulse. For a free head with known inertia and contact geometry, the change in angular momentum is the cross product of the ball impulse and the vector from the head's center of mass to the contact point. After removing the contribution of a center strike, two in-plane offsets remain unknown. One projected edge rate supplies only one equation. Two well-separated directions fixed to the same rigid head can supply two independent equations.

Run `cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- rotation-limit` from the repository root. The [saved synthetic results](../examples/benchmark/rotation-limit.json) cover 3,000 simulated driver strikes, a 40° off-axis view looking down 20°, and uniform offsets within ±18 mm horizontally and ±12 mm vertically. The table assumes independent 2° angular noise per frame at 240 fps. The rate difference uses two samples on either side, giving a noise standard deviation of twice the frame rate times the angle noise.

| Input to the idealized inverse | Horizontal MAE | Height MAE | Both within 5 mm |
| --- | ---: | ---: | ---: |
| Always predict center | 8.93 mm | 5.97 mm | 360 / 3,000 |
| One width edge | 2.47 mm | 5.97 mm | 1,121 / 3,000 |
| Width and height edges | 2.44 mm | 1.73 mm | 2,590 / 3,000 |
| All three angular velocity components | 2.05 mm | 1.42 mm | 2,822 / 3,000 |

This is a sensitivity calculation with instantaneous orthographic rates. It grants exact launch, face orientation and head inertia, with no occlusion, blur, shaft torque or turf contact. Angular noise is an assumption. The simulated second edge must follow the head rigidly. A moving highlight or flexing shaft might not. The zero-noise inversion uses the same physics in both directions.

## Replay one phone recording

Install stable Rust, Cargo, FFmpeg and ffprobe and run

```sh
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- club-rotation private/shot.mov private/club.json
```

Use a fixed 1920 × 1080 landscape camera at 240 fps. Supply a JSON object with the following fields from a calibrated, undistorted [burst replay](BURST-REPLAY.md).

- `times` gives the original presentation timestamp of each frame in seconds. `impact_seconds` is the estimated impact time on the same clock, referenced to mid-readout.
- `ball` gives the refined stationary ball center as [x, y]. `focal` and ball coordinates use the 960 × 540 analysis image.
- `rotation` gives three rows for forward, right and up in camera coordinates. Use the final aligned rotation. `height_above_tee` is measured in meters. `readout` is the signed sensor scan time in seconds. Only zero radial distortion is supported.
- `club_mph` is the estimated incoming club speed. Optional `wood` selects the longer head and rising path prior. These are crop placement hints. Do not supply reference launch monitor data for these fields.

The detector searches for a moving bright stripe near a projected swing arc against a temporal median background. It uses full resolution in a crop around the ball. The arc assumes a speed ratio of 0.73 after impact and estimates row exposure times. It does not constrain the angle solution. Keep crop assumptions fixed throughout a comparison.

The output includes candidate observations and a `projected` object or null. Image angles increase clockwise. On each side, require at least two candidate angles from 2.75 to 16.5 ms from impact, spanning at least 3.4 ms, one within 9 ms. Reject low contrast, near-vertical detections, fits with RMS residual over 3° or absolute slope over 2.5°/ms. Two points fit a line exactly, so passing is weak evidence. Ball overlap, glints, shadows and changing perspective can all produce apparent rotation.

## Compare on paired data

From the repository root, run `cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- rotation-replay private/paired.npz`. The archive needs three chronological N × 4 arrays, one row per attempt with NaN for missing values. Use at least 15 attempts.

- `base` contains frozen estimates of horizontal strike offset in mm, strike height in mm, spin rate in rpm and signed axis in degrees. Use the same launch inputs across spin comparisons. Use an earlier historical median or a pre-existing strike model as a control.
- `truth` contains matched primary references in the same units, sign conventions and order.
- `cue` contains `before_deg`, `before_deg_ms`, `change_deg_ms` and `excess_deg`. The latter two are the change in fitted angular rate and the difference between the fitted lines at +8 ms. Use four NaNs for an absent reading.

Each target has a separate ridge correction with penalty 20, training-fold standardization and no intercept. Held inputs are clipped to three standard deviations. Fewer than ten eligible training examples, an incomplete cue or an absent estimate leaves the original prediction unchanged. The before-only control uses the same availability mask as the change model. Results include all comparable rows, the adjusted subset, and counts meeting both strict spin limits of 100 rpm and 1° on an individual shot. Axis error takes the shortest angular difference.

The five contiguous folds can train on later swings. The second comparison trains only on the first two thirds and scores the last third. Neither protects against tuning on the recording session. Check performance again on a separate date with independent timing calibration and strike labels before changing scoring. Keep personal footage, fitted weights and reference data private.

```sh
cargo test --locked --release --manifest-path rust/lead/Cargo.toml --lib spin_evidence::contrast::
```

## Follow-up

The [whole-head pose study](CLUB-POSE.md) compares a rigid 3D fit, a 2D template and short-flight motion cues on the same kind of recording.
