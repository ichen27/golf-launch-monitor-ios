# Does measured club contact improve a spin estimate?

This offline study separates two questions. First, does a measured delivery contain useful information beyond ball launch? Second, can a model use the delivery that one camera estimates? The app's live scoring, optical spin reader and bundled weights do not change.

## Reproduce

Use Python 3.13 with the repository requirements and Node 24. Start with the [balanced numeric pilot](SPIN-PILOT.md). No private data is needed to generate the pilot or run the tests.

```sh
mkdir -p private
node course/engine/spin-pilot.js private/pilot
python -m unittest discover -s tests -p 'test_spin_evidence.py'
node --test course/engine/spin-pilot.test.js
```

For the transfer study use local, authorized records. Keep all inputs, fitted parameters, videos and per-shot results private. Both commands require a new output path.

```sh
python -m vision.spin_session private/Camera-readings.csv private/Shot-crosswalk.csv \
  private/trackman.json private/dual-offline.npz private/session.npz
OMP_NUM_THREADS=1 python -m vision.spin_evidence private/history.csv \
  private/session.npz private/pilot private/study --hybrid
```

The optional `--hybrid` refits the [earlier impact benchmark](../spin_transfer.py) from its original 217,500 synthetic training events. Add `--archive private/all-reference.npz` to compare an existing eight-input archive with arrays `x` and `y`. This archive is evaluation-only and can overlap the phone session. The default simulation check uses development rows. Reserve `--split test` for a fixed study after model selection. Never use a pilot event or alternate camera view in both training and evaluation.

## Session and history inputs

- The crosswalk must identify the complete session with `Matched` and `Unmatched` opportunities, 1-based `trackman_no`, `tm_measurement_id`, and unique `dimple_no` for matches. Before-recording and phone-only events do not enter the opportunity count. Report the phone-only trigger count separately. Use chronologically ordered strokes with explicit time zones and primary measurements in SI units, degrees and rpm.
- The camera CSV needs one row for every match, including recovered launches. Use the same shot numbers, `replay_` and `trackman_` columns for `ball_mph`, `elevation_deg`, `direction_deg`, `spin_rpm`, `axis_deg`, replay columns for `club_mph`, `attack_deg`, `path_deg`, and reference columns for `carry_yd`, `carry_side_yd`. Use empty motion fields for no-reads.
- The frozen [pose fit](../vision/club_pose.py) supplies `launch` (N × 3), `pose` and `difference` (N × 18, in PARAMETERS order). Match rows by unique replay launch triples to five decimals. Use the bright fit for horizontal offset and the difference fit for vertical offset, speed, attack, path, loft and face. These are launch-regularized image estimates. They can exist when an independent club tracker abstains. No stored pose truth or reference club labels enter the predictors. A fitted rigid face can differ from the local contact normal of a curved wood.
- For another capture pipeline, provide the session NPZ directly. Include a local ISO date `day`, a scalar opportunity count `attempts`, unique `id` vector and row-aligned matrices. `phone` and `reference` have ten columns in the order below. `replay` and `truth` are spin rate and axis, `landing` is reference radial carry and signed rightward side, and `motion` is the independent phone club speed, attack and path. Missing estimates use NaN. Every evaluated row must have reference spin. Record additional missing attempts in the denominator.
- [History screening](../evaluate.py) uses only complete unflagged primary contacts before the evaluation day, with right or unspecified handedness. Supply the raw CONTACT_FIELDS, shot key, activity date ET, player dexterity and reduced accuracy columns. Measurement IDs, when present, must be unique. This cohort deliberately requires the same fields for every model. Smaller or mixed-activity cohorts may fail to represent a new session. Never infer a player's identity from handedness.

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
