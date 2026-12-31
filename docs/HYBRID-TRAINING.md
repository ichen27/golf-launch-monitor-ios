# Training a hybrid golf shot model

Predict ball launch from a club delivery, integrate the flight and estimate the distance from first landing to rest. This offline experiment follows the [impact protocol](IMPACT-EVIDENCE.md). It does not install a model on the phone or change scene generation. Normalized monitor outputs are simulated targets. Matching them cannot establish camera accuracy, physical equipment properties or outdoor performance.

| Stage | Inputs | Reference | Models |
| --- | --- | --- | --- |
| [Impact](HYBRID-IMPACT.md) | Selected club and seven raw delivery readings, with a right-handed input convention | Raw speed, elevation, direction, spin and axis | Browser reference, untrained impulse, direct prediction and learned contact corrections |
| [Air](HYBRID-AIR.md) | Supplied normalized launch | Normalized carry and side, peak, time and descent | Fixed physics, calibrated global and launch-dependent drag and lift |
| [Ground](HYBRID-GROUND.md) | Supplied normalized launch, time and descent, estimated terminal speed | Change in normalized radial distance from carry to total | Fairway control and learned effective dissipation |
| Connected shot | Club delivery only | Normalized first landing and total on rows with matching raw and normalized launch | Frozen controls, impact change alone, downstream change alone and full hybrid |

## Run a comparison

Build the [Rust study CLI](RUST-IMPACT.md#build-and-check) and add it to PATH. The synthetic checks run from the repository root.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml impact::
```

Keep outputs in a private directory outside the checkout. The source list is a text file with one original export per line. Paths are absolute or relative to the list. See [input requirements](IMPACT-EVIDENCE.md). Native course and range JSON can be mixed with the historical CSV. Omit scorecards and other copies. A duplicate raw identity is an error. For air and ground provide complete, explicitly normalized records free of both raw and normalized warnings. Blank normalized CSV warnings or JSON null mean no exported warning. Raw outcomes never fill missing normalized fields.

Set `PATHS` to that source list and `RUN` to an existing private directory. To reserve all dates starting on 2026-12-20 for a chronological check, run

```sh
lead evidence "$PATHS" "$RUN/evidence"
lead verify-evidence "$RUN/evidence"
HYBRID_PIN=$(lead hybrid train "$RUN/evidence" 2026-12-20 "$RUN/hybrid")
printf '%s\n' "$HYBRID_PIN"
```

Choose the cutoff before comparing results. Allow at least three earlier supported dates per stage and two training dates in every fold. Each trial covers all three stages. Check the inventory's `shots_sha256` against your independently recorded value before reuse. Save the printed manifest SHA-256 separately from the run. Replay checks this pin and every listed output. Always choose new output paths.

## Read the results

* `folds.json` maps every private shot key to its Eastern activity date and fold. Use it for all derivatives of every swing. `split.json` stores the digest, attempts, eligibility counts and date plan. A later block has fold −1. Development holds out whole dates, grouping dates round-robin beyond 24 to cap the number of refits.
* `impact.json`, `air.json` and `ground.json` contain development comparisons. Fit each candidate on other dates. For the ground comparison, refit the chosen air architecture on training dates only and share its predicted terminal speed. Compare each impact fit with and without velocity-only examples. A spin warning masks both spin components. The primary comparison always scores complete labels.
* `choices.json` and `frozen.json` fix the chosen variants and their pre-cutoff fits. `transfer.json` evaluates these fits on the later dates. Each comparison reports coverage, common reads, absolute errors, tails and signed errors where defined. The selected model also has date, activity, selected-club and offset groups. Offsets beyond 10 mm horizontally or 8 mm vertically name descriptive groups only. Historical dates seen during earlier development remain retrospective evidence.
* `candidate.json` refits the chosen configurations on all eligible dates after scoring. The transfer scores belong to the earlier fit. Keep every artifact private, including transformed kernel centers. The manifest records input, output and executable hashes. Keep the original source revision and binary for exact replay. A different build can load compatible states.

The ranking selects a research candidate within the learned physical models. Fixed and unconstrained models are controls. Prefer converged fits with the fewest no-reads. Then minimize 50% mean shot loss, 35% mean of date means, and 15% 90th-percentile shot loss. Check sparse dates separately because a single shot can represent a whole date. These weights are modeling choices. Selection does not automatically promote or deploy a model.

For impact use the mean of absolute errors scaled by 3 mph, 1°, 1°, 600 rpm and 4°. Wrap direction and axis on a circle. For air split the loss equally between 2D miss in yards and the mean errors scaled by 1 yd, 1 yd, 4 ft, 0.2 s and 3°. Reconstruct the reference forward coordinate assuming forward landing. Exclude modeled backward landings from this comparison as no-reads. Use absolute rollout error divided by 3 yd for ground. The connected test uses only joint references with the same launch to within 0.00001 in each native reporting unit. Evaluate the full input population alongside paired reads to expose support changes.

## Predict and update

The following synthetic example exercises a club-only prediction. Speeds use mph, angles use degrees and strike offsets use mm, positive toward the toe and upward. Keep JSON outputs with the same ordered delivery inputs. A null indicates an unavailable output.

```sh
cat > "$RUN/example-delivery.json" <<'JSON'
[{"hand":"Right","club":"7Iron","delivery":{"club_mph":80,"attack_deg":-4,"path_deg":1,"face_deg":0,"loft_deg":24,"toe_mm":2,"high_mm":-3}}]
JSON
lead hybrid predict "$RUN/hybrid" "$HYBRID_PIN" "$RUN/example-delivery.json"
```

Before refitting, set `NEXT_PATHS` to a list containing **only the later exports**. Use the same source revision. The scorer rejects changed model artifacts, reused shot identities and dates at or before the latest fit date. A partial-only session still yields a velocity comparison. Preserve the prospective report even if the session performs poorly.

```sh
lead evidence "$NEXT_PATHS" "$RUN/later"
lead hybrid score "$RUN/hybrid" "$HYBRID_PIN" "$RUN/later" "$RUN/new-check.json"
```

After scoring, build a new inventory from the full history with each export included once. Train into a fresh directory with a separately chosen cutoff. Recheck held-out errors, tail behavior, no-reads, physical constraints, equipment changes and performance by course and range. More examples from one setup can still hurt another. Obtain fresh independent observations before a physical accuracy claim. Camera validation uses the separate [launch benchmark](LAUNCH-BENCHMARK.md).
