# Does measured club contact improve a spin estimate?

This offline study separates two questions. First, does a measured delivery contain useful information beyond ball launch? Second, can a model use the delivery that one camera estimates? The app's live scoring, optical spin reader and bundled weights do not change.

## Reproduce

Use stable Rust, Cargo and Node 24 from the repository root. The [Rust study](../rust/lead/src/spin_evidence.rs) calls the shared JavaScript first-landing solver. These public tests and the [balanced numeric pilot](SPIN-PILOT.md) require no private data.

```sh
mkdir -p private
node course/engine/spin-pilot.js private/pilot
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib spin_evidence::
node --test course/engine/spin-pilot.test.js
```

To rebuild a paired session, use local, authorized records and a new output file. Keep all inputs, fitted parameters, videos and per-shot results private.

```sh
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- \
  spin-session private/Camera-readings.csv private/Shot-crosswalk.csv \
  private/trackman.json private/dual-offline.npz private/session.npz
```

Use the session with [delivery calibration](DELIVERY-CALIBRATION.md) and [flight calibration](FLIGHT-CALIBRATION.md). The former spin-evidence and spin-transfer entry points remain retired under the [environment policy](ENVIRONMENTS.md). Their frozen comparisons are available as offline Rust library functions.

- [`evaluate`](../rust/lead/src/spin_evidence/study.rs) takes the history path, loaded session, numeric pilot directory, split and optional previous-model predictions. `Study::save` writes the summary and aligned arrays to a new directory. Use `dev` for reproduction. Reserve `test` for a fixed study after model selection. Never use a pilot event or alternate camera view in both training and evaluation.
- [`Hybrid::frozen`](../rust/lead/src/spin_evidence/transfer.rs) refits the earlier impact benchmark with 217,500 synthetic training events. `previous_model` supplies the optional predictions and diagnostics. Its optional eight-input archive holds `x` and `y` for evaluation only and can overlap the phone session.

## Session and history inputs

The Rust replay matched the archived spin and first-landing predictions for every paired shot to within 0.000001 in stored units, including the same missing values. Independent refits on the earlier dates and the synthetic evaluation panel produced small aggregate differences. Across those panels, mean absolute error changed by at most 0.027 rpm and 0.00033° in the original Mac replay. Read counts and strict joint passes remained unchanged. The archived results below are preserved.

- The crosswalk must identify the complete session with `Matched` and `Unmatched` opportunities, 1-based `trackman_no`, `tm_measurement_id`, and unique `dimple_no` for matches. Before-recording and phone-only events do not enter the opportunity count. Report the phone-only trigger count separately. Use chronologically ordered strokes with explicit time zones and primary measurements in SI units, degrees and rpm.
- The camera CSV needs one row for every match, including recovered launches. Use the same shot numbers, `replay_` and `trackman_` columns for `ball_mph`, `elevation_deg`, `direction_deg`, `spin_rpm`, `axis_deg`, replay columns for `club_mph`, `attack_deg`, `path_deg`, and reference columns for `carry_yd`, `carry_side_yd`. Use empty motion fields for no-reads.
- The archived pose fit supplies `launch` (N × 3), `pose` and `difference` (N × 18, in PARAMETERS order). Match rows by unique replay launch triples to five decimals. Use the bright fit for horizontal offset and the difference fit for vertical offset, speed, attack, path, loft and face. These are launch-regularized image estimates. They can exist when an independent club tracker abstains. No stored pose truth or reference club labels enter the predictors. A fitted rigid face can differ from the local contact normal of a curved wood.
- For another capture pipeline, provide the session NPZ directly. Include a local ISO date `day`, a scalar opportunity count `attempts`, unique `id` vector and row-aligned matrices. `phone` and `reference` have ten columns in the order below. `replay` and `truth` are spin rate and axis, `landing` is reference radial carry and signed rightward side, and `motion` is the independent phone club speed, attack and path. Missing estimates use NaN. Every evaluated row must have reference spin. Record additional missing attempts in the denominator.
- [History screening](../rust/lead/src/impact/evaluation.rs) uses only complete unflagged primary contacts before the evaluation day, with right or unspecified handedness. Supply the raw launch, club, strike and spin fields, shot key, activity date ET, player dexterity and reduced accuracy columns. Measurement IDs, when present, must be unique. This cohort deliberately requires the same fields for every model. Smaller or mixed-activity cohorts may fail to represent a new session. Never infer a player's identity from handedness.

## What each estimator sees

| Group | Information available to the model |
| --- | --- |
| launch | Ball speed (mph), elevation and direction (degrees) |
| motion | Launch plus club speed (mph), attack and path (degrees) |
| strike | Motion plus offset toward toe and height above center (mm) |
| face | Motion plus dynamic loft and absolute face angle (degrees) |
| full | All ten inputs in the order launch, motion, face, strike |
| hybrid | The earlier eight-input model uses face minus path. It derives axis from the club and ball velocity plane. Its rate uses angular impulse with a learned fallback. |

Each forest uses 128 randomized trees, minimum leaf size three and a fixed seed. It predicts two spin components, then recovers rate and signed axis. Compare the history fit, the simulation fit and an equal-weight vector average. The date check holds out each whole historical day in turn. It includes later dates when testing earlier dates. The separate phone comparison trains only on preceding dates. A previously studied phone session remains exploratory.

## Read the results

`summary.json` reports read counts, mean and 90th percentile absolute error and strict simultaneous success below 100 rpm and 1°. Missing estimates never pass. Divide successes by all opportunities for end-to-end coverage. The phone table keeps the independent motion model's no-reads and a separate launch fallback. Use its paired comparisons on common reads. Bootstrap ranges resample paired shots within one session and cannot establish between-session uncertainty.

The complete-contact tables keep the same finite rows when substituting measured inputs. For Hybrid, the diagnostic evaluates all 256 combinations of eight phone and reference inputs. The reported reduction averages each input's marginal change in absolute error over every substitution order. Positive values mean less error. This distributes interactions without proving causation. The mixed states need not describe possible physical impacts. A change in path also changes the derived face-to-path angle.

`spin.npz` and `landing.npz` contain per-shot predictions and controls keyed by the session IDs. [The flight adapter](../course/engine/spin-flight.js) takes a JSON array of five-number launch tuples and returns radial carry and signed side in yards at first contact. It keeps null entries for unsupported shots. The comparisons freeze phone launch and use the shared engine's level, still-air defaults. Only the all-measured control also changes speed and angles. Carry error can improve through cancellation with flight-model error. Always inspect spin and landing separately.

For blind camera checks see [the training video adapter](ENGINE-VIDEO.md). Fresh simulation tests measure consistency with the generator. A new session with independently measured timing, target direction and club labels is required to assess phone generalization.
