# A controlled impact session

Use a single measured 7-iron, shaft, ball model and clean lie. The goal is to test whether **independently measured incoming head rotation** improves the existing Arc Lab solver. Capture the ball and head after contact for scoring. Do not derive an input from ball speed, spin, smash factor, restitution or the landing.

The [batch reducer](../rust/lead/src/flight/indoor/material/session.rs) works with [calibrated 3D marker tracks](IMPACT-MEASUREMENT.md) and the [equipment replay](EQUIPMENT-REPLAY.md). It cannot infer those tracks from a TrackMan export. Keep recordings, physical surveys, row assignments, profiles and results together outside Git and training directories. Use stable Rust and Node 24. Choose a new output directory for each command.

## Freeze the pilot

Use a stable setup ID for the exact head, shaft and ball in the private equipment library. Check the rig with a known rotation. Set `ARC_LAB` to the trusted checkout matching Dimple’s pinned engine. The plan command checks the revision and validates every setup in the library with Arc Lab’s `checkSetups` before writing any files. An invalid unused setup also blocks the plan. You can set `ARC_MATERIAL_CHECKOUT` instead of passing `--arc`. These checks verify the solver inputs. They cannot establish which equipment was used on the rig.

For example, with the setup ID, library file and private output root set in the shell, plan one day as follows. The date, 25 and 35 m/s speeds and 10 mm offsets are illustrative targets. Choose feasible values before the first attempt.

```sh
lead impact-session plan "$SETUP_ID" 2027-01-08 "$LIBRARY" "$OUT/pilot" \
  --arc "$ARC_LAB" --seed 818 --approach-mps 25 35 --offset-mm 10
```

Each of four independently shuffled blocks includes every combination of center, toe, heel, high and low with two speeds. Follow `schedule.csv` in slot order. Speed means the component of the struck point's approach along the local face normal relative to a stationary ball. It can differ from the club's center speed. Offsets project onto the central face plane in millimeters, positive toe and high. Use a separate experiment for brush or turf contact.

Archive `plan.json` before collection. It records the engine pin, library file digest, assembly IDs, targets and order. A later change to these files invalidates the audit. Keep failed attempts and misses in their original slots, including strikes that missed the target zone.

## Fill the capture template

Complete the generated `capture.json`. Keep `planSha256` unchanged and enter the actual calendar `date`, `setupId` and `faceCenterM`. The latter is a surveyed three-component vector from mass center to geometric face center in meters in the solver's center-face axes. Record a common synchronization event for the marker tracks and launch monitor. Check each pairing against that event before inspecting outcomes.

| Attempt field | What to supply |
| --- | --- |
| `slot` | One-based planned attempt. Missing slots and null records remain in the denominator. |
| `record` | One [impact record](IMPACT-MEASUREMENT.md#record-and-units). The survey, arm and inertia must use the same local frame. |
| `centerFromLocal` | A surveyed orthogonal 3 × 3 matrix taking local **position** vectors to Arc Lab's center normal, toe and up axes. Supply the matrix for each strike. |
| `source`, `row` | One-based export and original row, counting skipped records. Enter both for a paired, eligible range shot with a complete club delivery. Leave both null for a lab-only shot. Do not renumber after exclusions. |

Resolve coordinates before fitting. Reconstruct the rigid poses in right-handed coordinates. For an aligned local frame pointing normal, **heel**, up and a center frame pointing normal, **toe**, up, the matrix is `[[1,0,0],[0,-1,0],[0,0,1]]`. This example assumes coincident normal and up axes. Account for face curvature or roll before using it. The reducer applies the matrix to position and its determinant sign times the matrix to angular velocity. This preserves the sign of the rotational contribution to contact speed under a reflection. Do not mirror the rates manually a second time.

```sh
lead impact-session audit "$OUT/pilot/plan.json" "$OUT/pilot/capture.json" \
  "$LIBRARY" "$OUT/pilot-audit"
```

- `audit.json` retains all 40 attempts, the pre-contact and measurement errors, and the measured strike offsets and approach speed. The ten groups use **planned** conditions. Compare actual strikes and speeds with targets. Each metric has its own count, mean and sample standard deviation. Spread is null for fewer than two observations. The spread includes strike variation and instrument noise.
- `incoming` counts usable pre-contact tracks. `measured` counts successful two-sided measurements. `mapped` counts incoming tracks with export links. All three may differ. Apparent restitution and ball-to-head energy fractions outside the passive range remain visible. Spin-inclusive fractions require independently measured spin and inertia.
- `control.csv` and `rotation.csv` contain the same mapped rows. The control uses the assembly's ordinary rate assumptions. The rotation map adds only pre-contact rates in rad/s. Missing ball data or a failed post-impact fit cannot remove a valid incoming track. To freeze these maps before seeing outcomes, first run the audit on pre-contact data alone in a separate directory and verify both maps match after completing the records.

## Test a different date

Fit any settings using the pilot alone. Save the candidate library separately with the same assembly IDs. Lock it before collecting or opening the second date. Choose a new seed, keep the targets and apparatus fixed, and use the original pilot audit with both commands.

```sh
PILOT="$OUT/pilot-audit/audit.json"
lead impact-session plan "$SETUP_ID" 2027-01-15 "$CANDIDATE" "$OUT/check" \
  --arc "$ARC_LAB" --seed 819 --approach-mps 25 35 --offset-mm 10 --after "$PILOT"
# Collect the follow-up and complete its capture.json.
lead impact-session audit "$OUT/check/plan.json" "$OUT/check/capture.json" \
  "$CANDIDATE" "$OUT/check-audit" --after "$PILOT"
```

The follow-up requires a later date, a distinct seed, unchanged assembly IDs and targets, and the matching pilot audit. The audit rejects duplicate slots, repeated source rows within a session and exact copies of accepted incoming head tracks within or across the two days. Hashes detect accidental changes. They cannot establish when data were seen, whether the equipment was correctly identified or whether a different recording is genuinely independent. Preserve the original timestamps, setup survey and frozen files for review.

## Compare the same attempts

For the [verified release and pinned engine](OMNI-FULL-SCENE.md#individual-trackman-flights-in-omniverse), bake both maps with the **same** export order and frozen candidate. Keep at least one eligible mapping. Use the same comparison on pilot data only for development.

```sh
for mode in control rotation; do
  lead trackman-replay "$SCENES" "$ARC_LAB" "$OUT/$mode" "$EXPORT" \
    --golf-study "$CANDIDATE" --setup-map "$OUT/check-audit/$mode.csv"
done
lead impact-session compare "$OUT/check-audit" "$OUT/control" \
  "$OUT/rotation" "$OUT/scores"
```

The frozen rotation protocol excludes `--range-air`, `--impact-response` and `--club-corrections`. Its plan pins only the original equipment library and row maps. Run any corrected or normalized-air comparison as a separate range study.

`paired.json` checks the revision, library, row maps, equipment, original deliveries and reference fields before comparing the **club-only** paths. Both successful simulations are required for a pair. Inspect each arm's failed rows even when mean error improves. A missing lab outcome still permits a landing comparison. `landingYd` is distance to the normalized range first landing in yards. It is a virtual reference. The measured-launch paths never enter this score.

The remaining errors use synchronized lab measurements. Rows report simulated minus observed values. Group metrics report mean absolute error and paired count. Inspect `trackmanMinusSurveyMm` for mismatched rows or offset conventions before interpreting a difference. The two components are toe and height. Ball speed in mph uses the independently observed 3D ball track. Head rates use the shaft's body-frame `headRadS` in normal, toe, up order, in rad/s. Approach and separation use m/s, ball translation energy uses joules, and restitution and energy fractions are dimensionless. Use the full energy fraction only where spin was measured. Check axis signs, surface survey, timing and head inertia before interpreting small changes. Reserve a new date for any subsequent revisions.

## Check the workflow

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib -- flight::indoor::material::session::
ARC_MATERIAL_CHECKOUT="$ARC_LAB" LEAD_PACKAGE="$(dirname "$SCENES")" \
  cargo test --locked --manifest-path rust/lead/Cargo.toml --lib -- flight::indoor::material:: --include-ignored
```

The optional second run uses OpenUSD and the pinned engine with a fictional assembly and synthetic marker windows. It verifies the replay wiring. It cannot establish real collision accuracy.
