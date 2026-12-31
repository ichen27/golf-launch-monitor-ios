# Correct a selected club in a private TrackMan replay

When the player changes clubs but the recorded selection stays the same, the
simulator can apply the wrong head properties to a valid strike. Keep the source
export intact. Run the [ordinary replay](OMNI-FULL-SCENE.md#individual-trackman-flights-in-omniverse)
first, then run a separate comparison with a private correction file.

## Record independent evidence

Use the same measurement ID from the raw and normalized fields. Write a UTF-8
CSV with the exact header below. The IDs in this example are fictional.

```csv
measurement_id,expected_club,replacement_club,evidence
example-a,7Iron,4Iron,player_recollection
example-b,PitchingWedge,Driver,verified_video
example-c,Driver,3Wood,equipment_log
```

- Copy the original club code exactly. Both club codes must map to distinct
  supported profiles in [the importer](../rust/lead/src/flight/indoor/material/trackman/inputs.rs).
- Use one of the three evidence categories shown above. Save the underlying
  log, identifiable footage or dated recollection privately. The importer
  checks the declaration only. Recollection can be wrong.
- Set the correction before comparing results. Never choose a club from a
  predicted distance, a launch outcome or a device's estimated category.
  Report all corrections, including those that increase errors.
- Each ID must occur in exactly one input attempt with an eligible normalized
  range shot and a complete supported raw delivery. Repeated IDs, a mismatched
  original club, missing readings, unsupported handedness and extra columns
  fail the import. A correction cannot supply missing measurements or bypass
  the solver's strike limits.

## Replay and audit

Use the same release, calibration, exports and file order for both runs. Keep
the CSV, original exports and results outside Git and training directories.

```sh
lead trackman-replay "$SCENES" "$ARC_LAB" "$OUT/selected" "$EXPORT"
lead trackman-replay "$SCENES" "$ARC_LAB" "$OUT/corrected" "$EXPORT" \
  --club-corrections "$PRIVATE/club-corrections.csv"
```

In Rust, call [`lead::flight::material::trackman::inputs::read_exports(paths, Some(csv_path))`](../rust/lead/src/flight/indoor/material/trackman/inputs.rs). The correction
changes the replay club and retains the original selection under
`club_correction`. The seven numerical club readings and normalized references
stay unchanged. The club simulation receives the corrected club and delivery.
The join key and evidence stay out of solver requests.

An [equipment library](EQUIPMENT-REPLAY.md) routes on the corrected club.
Update any explicit setup map to match. A different setup can also change the
ball and flight settings, so keep these identical to isolate a head change.

Check `Replay.csv` for the club used in each simulation and `ClubCorrections.csv`
for the original and replacement codes, evidence, map hash and status. The
audit includes any corrected shots later excluded by equipment selection.
`Review.json` summarizes the changes in `club_corrections`. Its overall
`excluded` and `club_status` counts retain other attempts and unavailable
predictions. Compare like-for-like shots and report any change in coverage.
Omitting the option preserves the original replay and produces no correction
report.

Run the synthetic import and routing checks with stable Rust. The optional OpenUSD replay uses the pinned Arc Lab checkout in `ARC_MATERIAL_CHECKOUT` and a verified NativeSweep package containing `Release` in `LEAD_PACKAGE`.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib -- paired_exports_and_id_based_correction
# Optional private replay
cargo test --locked --release --manifest-path rust/lead/Cargo.toml --lib -- --ignored detached_range_replays_launch_and_delivery_independently
```
