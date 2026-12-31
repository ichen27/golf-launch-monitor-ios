# Flight from measured launch

Check the [shared flight solver](../course/engine/flight.js) independently of camera pose, club inference and estimated spin. Compare the default level fairway in still air with one two-parameter drag and lift fit. Both use the same five primary measurements for each launch. This is a comparison with launch-monitor outputs, which may themselves be estimated.

## Run locally

Build the [Rust CLI](RUST-IMPACT.md#build-and-check) and use Node 24 with your own authorized launch-monitor export. Keep personal data and fitted parameters private. Choose a new destination and lock the development and test date boundaries before running. Example dates are illustrative.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml flight_calibration::chronology::
lead whole-flight private/history.csv private/flight-study \
  --dev-from 2025-01-01 --test-from 2025-06-01
```

Optionally append `--later private/range.json` to run one additional session after all CSV dates. Use a `VIRTUAL_RANGE` session with a `sessionId`, timezone-aware stroke times and original measurements. Its ball speed must be in m/s and landing distances in meters. This path converts them to the same units as the CSV.

The required CSV columns are `activity_date_et`, `activity`, `session_id`, `measurement_id`, `player_dexterity`, `reduced_accuracy`, `ball_speed_mph`, `launch_angle_deg`, `launch_direction_deg`, `spin_rate_rpm`, `spin_axis_deg`, `carry_yd` and `carry_side_yd`. Use one row per measurement. Normalized columns, club delivery and predicted launch inputs never enter this fit.

## How to interpret the report

Only **Virtual range** rows enter the ledger. The comparison uses the same right-handed, unflagged launch criteria as the [existing calibration](../course/engine/calibrate.js). The screening counts separate those exclusions, unusable landing references and invalid or unavailable launch inputs. A row receives just one screening outcome in that order. The two solver read counts and their intersection are reported on the usable subset. Retain all these counts with errors. They cannot measure missed camera captures.

- Training uses all dates strictly before the development boundary. The original robust landing fit requires at least 20 complete launches across three training dates. The parameters are percentages of default drag and lift, bounded to 75–125. A value at a bound can indicate a mismatch in the solver or conditions.
- Development ends immediately before the test date. Each date is assigned as a unit. The reader rejects a session crossing splits or a repeated measurement. The test evaluates the frozen training fit even if development failed. A split passes only if mean first-landing miss falls, carry and lateral mean absolute errors do not rise, and no baseline reads are lost. These are diagnostic flags. No setting is deployed.
- `summary.json` uses the intersection of valid predictions for each comparison. Carry is radial distance. Lateral distance is positive right. To measure two-dimensional miss the solver reconstructs forward distance as the positive square root of carry squared minus lateral distance squared. All three metrics refer to the first landing in yards. Roll is excluded.
- `candidate.json` always contains the training fit. A better score can reflect the conditions of these sessions and does not identify physical aerodynamic coefficients. Report whether earlier work used those sessions before claiming independent validation.

For a separate, downstream camera comparison call `lead::flight_calibration::chronology::predict(rows, settings)` on an N × 5 matrix of speed in mph, elevation and direction in degrees, spin in rpm and signed axis in degrees. Pass an empty JSON object for the default model or load the candidate JSON into a value. The returned N × 2 array holds carry and signed side in yards. Unsupported launch rows return a pair of NaNs. Maintain separate metrics for these camera predictions and the measured-launch study.
