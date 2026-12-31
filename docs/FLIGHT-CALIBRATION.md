# Isolate flight error from spin and launch error

This offline experiment predicts first landing on a flat, still-air virtual range. It holds the five launch inputs fixed while comparing different flight models. It makes no changes to live scoring, saved profiles or the Physics Lab bundle.

## Run the comparison

Build the [Rust CLI](RUST-IMPACT.md#build-and-check) and use Node 24 for the existing course solver. The tests use public fixtures. The study requires a private historical CSV and the matched session archive described in [Spin evidence](SPIN-EVIDENCE.md#session-and-history-inputs).

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml flight_calibration::
lead flight-calibration private/history.csv private/session.npz private/air-study
```

Optionally add `--delivery private/delivery/predictions.npz` from the [delivery comparison](DELIVERY-CALIBRATION.md). This adds `replay_split`, which keeps the archived phone launch and spin rate and changes only the estimated axis. The shot order, phone inputs, replay and spin rate must match. Supply a new output directory. Keep raw records, fitted parameters and per-shot files private.

[History screening](../rust/lead/src/impact/evaluation.rs) requires unique shot keys, an ISO activity date ET before the session day, Virtual range activity, right-handed convention, no reduced accuracy flags, and complete primary launch and flight fields. When present, measurement kind must be Measurement and nonempty measurement IDs must be unique among included rows. A clear flag field does not prove that every quantity was directly observed.

- Launch columns are `ball_speed_mph`, `launch_angle_deg`, `launch_direction_deg`, `spin_rate_rpm` and `spin_axis_deg`.
- Training outputs are `carry_yd`, `carry_side_yd`, `max_height_ft`, `hang_time_s` and `landing_angle_deg`. Use the primary columns throughout. The separate [normalized study](RESEARCH.md) uses a different convention.
- Require three or more earlier dates with at least 20 training shots after withholding any one date. Each historical fold excludes that whole day from all fitting. The pooled score weights each eligible shot equally, so a large date can dominate it. Later dates may help predict earlier historical days. The separate session evaluation uses only preceding dates.

## Controls

All models receive speed, launch angle, direction, spin rate and signed spin axis at inference. None receive measured landing, club labels or date. Ground travel is excluded.

| Key | Model | Training targets |
| --- | --- | --- |
| `default` | [Shared laboratory solver](../course/engine/flight.js) at its default settings | None |
| `constant` | One drag scale and one lift scale for the whole flight and all shots | First landing |
| `adaptive` | Four pairs of drag and lift scales, interpolated once per launch | First landing |
| `older_default` | [Five aerodynamic coefficients](../rust/lead/src/launch.rs) at their initial values | None |
| `older_landing` | Same five coefficients, refitted per fold | Carry and signed side only |
| `older_refit` | Same five coefficients, refitted with the established [loss](RESEARCH.md#flight-model) | Carry, signed side, peak height, hang time and landing angle |
| `shared_refit` | [Course simulator](../course/physics.js) running the same coefficients as `older_refit` | No additional fit |

The first two fitted laboratory profiles use an 8 yd Huber threshold on planar miss, up to six Gauss–Newton updates, a 0.25 percentage point forward difference and bounds of 75–125% per scale. The constant control follows [the earlier experiment](../course/engine/calibrate.js). The adaptive model uses bilinear weights between 50 and 150 mph and between 0 and 0.6 surface-speed-to-flight-speed ratio at launch. Each coordinate clamps at the endpoints. Departing from the default by 10 percentage points adds a unit residual per parameter to stabilize weakly observed corners. The interpolation ignores direction and the sign of spin axis, preserving mirror symmetry.

The five-coefficient profiles adjust the shapes of the drag and lift functions throughout flight. The [game](../course/physics.js) and lab now share one solver. The game can pass all five coefficients directly. Lab sliders scale the three drag coefficients together and the lift numerator separately. Both paths derive air density from weather and use 5 ms flight steps. The Rust reproduction of the earlier solver uses 1.184 kg/m³ and 10 ms steps. Earlier reports called the original game comparison `older_js`. The new `shared_refit` measures transfer of the same five fitted coefficients to the shared solver. The comparison spans model families and calibration procedures. Differences cannot be attributed solely to the number of fitted parameters. Several parameters can produce similar landings. Fitted settings do not identify a ball's physical properties.

## Read the results

`summary.json` contains individual date folds, pooled history and five evaluations of the same matched session rows.

- `session` uses all five primary reference inputs to isolate flight.
- `replay` uses the archived phone launch and estimated spin. The recording session previously informed camera development.
- `replay_reference_rate` and `replay_reference_axis` substitute one reference value at a time.
- `replay_reference_spin` substitutes both. The changes diagnose sensitivity to recorded spin. These mixed inputs do not represent an independently achievable camera reading.

Each output archive stores its launch matrix, the reference pair of radial carry and signed rightward displacement, and one prediction matrix per model in yards ordered as radial carry, forward and right. `history.npz` stores the out-of-fold predictions and date. Session files retain the paired IDs.

Each panel reports the full row count, valid reference count and per-model reads. Errors use their common intersection. Carry and side bias are prediction minus reference. Planar miss uses signed forward and right displacement. The reference export lacks forward coordinates, so only use forward landings as targets. Their forward component is the positive square root of carry squared minus side squared. Predicted positions retain the signed forward coordinate even for a shot curving behind the start. `within_5yd` uses strictly less than 5 yd of planar miss. The historical `max_game_vs_python_miss` field reports the largest matched separation in yards. The session opportunity count includes missing captures. An unmatched attempt cannot establish phone accuracy.

These comparisons measure agreement with virtual first landings. An improvement using reference inputs can coexist with a worse estimate from phone inputs if errors sometimes cancel. Verify on another session before considering any scoring change. Real outdoor landing accuracy requires independent measurements.
