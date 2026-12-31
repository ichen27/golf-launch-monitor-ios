# Seven-iron spin in the Omniverse scenes

**Development experiment.** An optional contact profile now drives the launch, recoil and flight of the same iron across all four venues. Arc Lab remains the default. The iPhone capture, scoring and installed weights are unchanged.

## What changed

- [Ball compression and face friction](COMPLIANT-STRIKE.md) determines speed, elevation, direction, total spin and signed axis from the club delivery. Contact losses and head rotation are accounted for separately. The exporter rejects a soil strike before separation.
- [Joint dynamics](JOINT-DYNAMICS.md) estimates the external support and joint moments implied by a recorded or rendered motion. The selected participant's mass is used for the body calculation. The animated motion still determines the strike. The inverse solve diagnoses whether it is plausible.
- [Turf validation](TURF-VALIDATION.md) scores first contact and runout separately and supplies a field measurement protocol. Divot geometry is conditional on the supplied lie.

## Reproduce the comparison

Use Node 22+ and the Rust and OpenUSD prerequisites for [the contact scene](OMNI-CONTACT.md). Run the unit checks without any recordings.

```sh
node --test tests/compliant_strike.test.mjs tests/arc_trajectory.test.mjs tests/spin_study.test.mjs
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib venue::variants::orbit::dynamics::
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib -- venue::variants::turf::validation::
```

Keep private media, per-shot rows, identifiers and fitted profiles out of Git. Use a new directory with the following JSON arrays. Supply a unique opaque string `id` per attempt and local ISO `day`. Include no-reads. A null delivery or a missing delivery field prevents a contact estimate. Never impute a center hit.

| File | Additional fields |
| --- | --- |
| train.json, dev.json | `delivery` and `reference` as below, with all development dates after training |
| inputs.json | Later delivery, optional `clip` and `phone`, no reference labels |
| key.json | One matching `reference` for each input, used only after prediction |

```json
{
  "id": "example",
  "day": "2025-01-01",
  "delivery": {"club":"7 Iron","clubSpeed":75,"path":0,"attack":-4,"face":1,"dynamicLoft":23,"side":3,"height":-1},
  "reference": {"speed":99,"loft":18,"direction":0.8,"spin":4500,"axis":2}
}
```

Speed is mph. Angles are degrees, positive toward the right for horizontal directions and axis. Side and height are millimeters toward the toe and high on the face. Spin is total rpm. The phone launch and existing estimate use the same fields as the reference. Clip metadata includes `club` (exact selection `7 iron`) and `orientation` (wide or portrait). The phone alternative only uses estimated ball speed and elevation, retaining the existing axis. Wrong clubs and no-reads stay out of the paired score. For a separate club reconstruction trial use the phone estimates as `delivery` in a separate directory and identify their origin.

```sh
R=private/study
lead measurement-splits "$R/inventory.jsonl" --holdout-session
node vision/spin_study.mjs fit "$R" "$ARC_LAB_CHECKOUT"
node vision/spin_study.mjs predict "$R" "$ARC_LAB_CHECKOUT"
node vision/spin_study.mjs score "$R"
node vision/spin_study.mjs sessions "$R" "$ARC_LAB_CHECKOUT"
node vision/spin_study.mjs retry "$R" "$ARC_LAB_CHECKOUT"
node vision/spin_study.mjs rescore "$R"
lead shot-physics "$SCENES" "$ARC_LAB_CHECKOUT" private/scene \
  --contact "$R/guarded.json" --body-kg 64
lead joint-dynamics private/scene/Fairway/Swing.usdc private/body
```

The [combined split inventory](MEASUREMENT-SPLITS.md) uses one monitor row per event plus a phone row for each matched clip, with shared event, family and session IDs. The historical comparison uses day/session isolation. Unknown player and venue coverage precludes a test claim. Output files are exclusive. Reusing a directory with old outputs fails.

The primary fit searches 420 material profiles on earlier complete deliveries. The spin MAE winner and a weighted multi-output winner compete with the default setting on subsequent development dates. The weighted cost adds 100 times speed MAE, 250 times elevation MAE, 70 times axis MAE and 200 times direction MAE to spin MAE. The separate phone fit estimates spin from speed and a bounded speed-by-elevation term with five ridge penalties. Results are in `results.json`.

The exploratory check in `recheck.json` uses the same grid. It first limits MAE regressions on **each** earlier date to 1 mph, 0.4° elevation, 0.5° direction and 1.5° axis. It then minimizes the worst date's spin MAE relative to Arc Lab. If no profile passes, the first rank component in `sessions.json` is positive and flags the smallest worst violation. The rolling diagnostic uses only days up through each cutoff to select a profile and reports the next day's result. Run it before looking at fresh labels. The initial and exploratory selections share calibration data.

## Replay findings

The first model missed the improvement target on 25 complete in-range deliveries from 54 monitor-labeled seven irons. Its spin MAE increased from 683 to 1,001 rpm. Launch-only phone spin MAE changed from 1,553 to 1,489 rpm across 25 different paired readings. The 4.1% reduction missed the 5% target. The two groups intersected on 11 shots.

The session-based rule was devised **after seeing the first replay**. On the same monitor deliveries it reduced spin MAE to 474 rpm and improved 17 of 25. The 24-shot visit contributed all 17 wins. On the single eligible shot from the second visit, error rose from 63 to 589 rpm. With club inputs estimated from camera footage instead, Arc Lab and the new contact model were essentially tied on 26 shots (1,338 and 1,340 rpm). The landscape estimates come from an earlier offline image fit and the portrait estimates from Swift replay. This comparison cannot establish independent device accuracy.

In the four-venue example, contact lasted 0.500 ms and maximum ball compression was 3.85 mm. Predicted spin was 3,508 rpm against 4,666 rpm from the independent launch record. The original Arc result was 2,989 rpm. The example is conditional on the rig's simulated delivery. Neither material constants nor compression were measured.

Keep both models available for research. Require new paired visits with calibrated camera geometry, independent strike coordinates and reliable spin before considering a change to scoring. Assess signed axis, missed reads and high-percentile errors separately. An aggregate gain can hide a worse camera or visit.

The [camera delivery follow-up](IRON-REPLAY.md) holds these contact parameters fixed and replays the recorded seven irons with revised impact location, speed and loft estimates.
