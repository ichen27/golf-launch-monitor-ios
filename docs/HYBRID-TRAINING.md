# Training a hybrid golf shot model

Predict ball launch from a club delivery, integrate the flight and estimate the distance from first landing to rest. This offline experiment follows the [impact protocol](IMPACT-EVIDENCE.md). It does not install a model on the phone or change scene generation. Normalized monitor outputs are simulated targets. Matching them cannot establish camera accuracy, physical equipment properties or outdoor performance.

| Stage | Inputs | Reference | Models |
| --- | --- | --- | --- |
| [Impact](HYBRID-IMPACT.md) | Selected club and seven raw delivery readings, with a right-handed input convention | Raw speed, elevation, direction, spin and axis | Browser reference, untrained impulse, direct prediction and learned contact corrections |
| [Air](HYBRID-AIR.md) | Supplied normalized launch | Normalized carry and side, peak, time and descent | Fixed physics, calibrated global and launch-dependent drag and lift |
| [Ground](HYBRID-GROUND.md) | Supplied normalized launch, time and descent, estimated terminal speed | Change in normalized radial distance from carry to total | Fairway control and learned effective dissipation |
| Connected shot | Club delivery only | Normalized first landing and total on rows with matching raw and normalized launch | Frozen controls, impact change alone, downstream change alone and full hybrid |

## Run a comparison

Use Python 3.13 and Node 24. Install the dependencies in a virtual environment and run the synthetic checks from the repository root.

```sh
python3.13 -m venv .venv
source .venv/bin/activate
python -m pip install -r requirements-dev.txt
python -m unittest discover -s tests -p 'test_hybrid*.py'
```

Keep outputs in a private directory outside the checkout. The source list is a text file with one original export per line. Paths are absolute or relative to the list. See [input requirements](IMPACT-EVIDENCE.md). Native course and range JSON can be mixed with the historical CSV. Omit scorecards and other copies. A duplicate raw identity is an error. For air and ground provide complete, explicitly normalized records free of both raw and normalized warnings. Blank normalized CSV warnings or JSON null mean no exported warning. Raw outcomes never fill missing normalized fields.

For example, to reserve all dates starting on 2026-12-20 for a chronological check, run

```sh
python -m vision.hybrid train --sources /private/exports/paths.txt \
  --holdout 2026-12-20 --out /private/runs/first
```

The output directory must be new, with its parent already present. Choose the cutoff before comparing results. Allow at least three earlier supported dates per stage and two training dates in every fold. Each trial covers all three stages. Use `--expect-sha256` with the evidence inventory's `shots_sha256` to pin a particular raw version. To bound CPU usage set OMP_NUM_THREADS, OPENBLAS_NUM_THREADS and VECLIB_MAXIMUM_THREADS to one before training.

## Read the results

* `folds.json` maps every private shot key to its Eastern activity date and fold. Use it for all derivatives of every swing. `split.json` stores the digest, attempts, eligibility counts and date plan. A later block has fold −1. Development holds out whole dates, grouping dates round-robin beyond 24 to cap the number of refits.
* `impact.json`, `air.json` and `ground.json` contain development comparisons. Fit each candidate on other dates. For the ground comparison, refit the chosen air architecture on training dates only and share its predicted terminal speed. Compare each impact fit with and without velocity-only examples. A spin warning masks both spin components. The primary comparison always scores complete labels.
* `choices.json` and `frozen.json` fix the chosen variants and their pre-cutoff fits. `transfer.json` evaluates these fits on the later dates. Each comparison reports coverage, common reads, absolute errors, tails and signed errors where defined. The selected model also has date, activity, selected-club and offset groups. Offsets beyond 10 mm horizontally or 8 mm vertically name descriptive groups only. Historical dates seen during earlier development remain retrospective evidence.
* `candidate.json` refits the chosen configurations on all eligible dates after scoring. The transfer scores belong to the earlier fit. Keep every artifact private, including transformed kernel centers. `manifest.json` pins source, data and artifact hashes and records runtime versions. Preserve the corresponding source revision for replay.

The ranking selects a research candidate within the learned physical models. Fixed and unconstrained models are controls. Prefer converged fits with the fewest no-reads. Then minimize 50% mean shot loss, 35% mean of date means, and 15% 90th-percentile shot loss. Check sparse dates separately because a single shot can represent a whole date. These weights are modeling choices. Selection does not automatically promote or deploy a model.

For impact use the mean of absolute errors scaled by 3 mph, 1°, 1°, 600 rpm and 4°. Wrap direction and axis on a circle. For air split the loss equally between 2D miss in yards and the mean errors scaled by 1 yd, 1 yd, 4 ft, 0.2 s and 3°. Reconstruct the reference forward coordinate assuming forward landing. Exclude modeled backward landings from this comparison as no-reads. Use absolute rollout error divided by 3 yd for ground. The connected test uses only joint references with the same launch to within 0.00001 in each native reporting unit. Evaluate the full input population alongside paired reads to expose support changes.

## Predict and update

The following synthetic example exercises a club-only prediction. Speeds use mph, angles use degrees and strike offsets use mm, positive toward the toe and upward. Keep JSON outputs with the same ordered delivery inputs. A null indicates an unavailable output.

```sh
cat > /tmp/example-delivery.json <<'JSON'
[{"hand":"Right","club":"7Iron","delivery":{"club_mph":80,"attack_deg":-4,"path_deg":1,"face_deg":0,"loft_deg":24,"toe_mm":2,"high_mm":-3}}]
JSON
python -m vision.hybrid predict --run /private/runs/first /tmp/example-delivery.json
```

Before adding any new activity to training, run the frozen candidate against its original exports. Use the same source revision. The scorer rejects changed model artifacts, reused shot identities and dates at or before the latest fit date. A partial-only session still yields a velocity comparison. Preserve the prospective report even if the session performs poorly.

```sh
python -m vision.hybrid score --run /private/runs/first \
  --out /private/runs/new-check /private/exports/next-round.json
python -m vision.hybrid train --sources /private/exports/paths.txt \
  --holdout 2027-01-15 --out /private/runs/second /private/exports/next-round.json
```

In the second example the new activity is on or after January 15. Include each export once in every subsequent source list. Refitting uses all eligible history, not only the latest swing. Recheck held-out errors, tail behavior, no-reads, physical constraints, equipment changes and performance by course and range. More examples from one setup can still hurt another. Obtain fresh independent observations before a physical accuracy claim. Camera validation uses the separate [launch benchmark](LAUNCH-BENCHMARK.md).
