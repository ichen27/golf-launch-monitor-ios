# Physics-informed impact research

Start with a forward prediction of the ball's velocity and spin at separation from the club. The camera, flight and ground models can then be evaluated separately. [Brunton's overview](https://www.youtube.com/watch?v=JoFW2uSd3Uo&t=559s) motivates the five choices below. This is a research protocol. The app, replay solvers, training assets and approved camera data stay unchanged.

## Shared experiment

1. **Question.** Does a learned contact response improve raw launch predictions on new sessions while satisfying mechanical constraints? Separately test predicted motion against independent physical observations. Agreement with a calculated normalized landing cannot establish a correct collision.
2. **Evidence.** Use the same versioned inventory for every model. For development, hold out whole activity dates (Eastern time), including all derivatives of each shot. Fit scaling, coefficients and any model selection using only the remaining dates. Freeze before testing on fresh sessions. Keep course and range outcomes identifiable when reporting coverage.
3. **Architecture.** Compare unchanged physics, a direct launch predictor and bounded learned changes to a contact solver. Test a constrained combination only after measuring complementary errors on out-of-fold predictions. [Discrepancy modeling](https://www.youtube.com/watch?v=7n7xaviepKM&t=268s) motivates starting with small corrections. Share one contact calculation for velocity and spin. Check momentum, torque impulse and energy with declared external work and losses.
4. **Loss.** Compare ball speed (mph), elevation and direction (degrees), spin rate (rpm) and axis (degrees, circular errors) separately. Use only trusted targets per row. Score coverage on every attempt, errors on shared reads and the tail by club, date and strike. Keep predicted-launch and supplied-launch flight results separate.
5. **Optimization.** Fit within physical bounds and compare against frozen controls. Use the same downstream flight settings for the impact comparison. Keep a log of revisions, source hashes, exclusions and failures. Preserve historical scores as development evidence.

## Build a private inventory

Python 3.13 with time zone data is sufficient. From the repository root, supply historical TrackMan CSV and native activity JSON paths. Use original activities once. Scorecards, normalized replays, simulations and video derivatives would double count or contaminate the inputs. Use a fresh destination under an existing private directory.

```sh
python - /private/data/run-01 /private/data/Trackman-Shots.csv /private/data/Simulator.json <<'PY'
from sys import argv
from vision.impact_dataset import write_inventory
report = write_inventory(argv[2:], argv[1])
print(report["by_activity"])
PY
```

The [reader](../vision/impact_sources.py) accepts the raw export fields in its delivery and launch maps. CSV uses mph, degrees, mm and rpm. Native VIRTUAL_RANGE and SIMULATOR use m/s and metres before conversion. A missing numeric reading is null or a blank CSV field. Malformed records and duplicate identities fail the import. The key uses the original measurement ID or a separate shot-key namespace. Check provenance for copies exported with different or missing IDs.

- `shots.jsonl` keeps the raw reading in the units above, one-based source and row, activity, date, selected club, handedness, flags and target masks. Keys are private. Never pass identity, date, flags, split, launch targets or landing to a club-only predictor.
- `summary.json` records input hashes in order, output hash and coverage. Compare these before pooling runs. A different source list or label policy needs a separate version. The files and any surveys stay outside Git.
- The [screen](../vision/impact_dataset.py) treats a blank CSV warning field or a null JSON warning value as no exported warning. Missing quality metadata, unrecognized warnings and suspected ghost shots block labels. A spin-rate or spin-fit warning masks rate. For joint spin supervision require **both** rate and axis. A carry flag alone does not invalidate observed launch speed.
- `velocity_candidate` requires usable speed and both angles. `impact_velocity_candidate` also needs the selected club, club speed, attack, path, face, dynamic loft and two strike offsets. `impact_full_candidate` adds spin rate and axis. Candidates can still have uncertain club identity, handedness, units or geometry. Audit these before fitting. Preserve unsupported examples with reasons, including failed solver calls.

## Test a measured face

The former generic ellipse describes one solver's supported inputs. It has no vote in observation quality. Keep the original coordinates even for shots that solver cannot run. Do not clamp, infer a perimeter from successful shots or replace a missing reading with an alternative chosen by outcome.

Pass an independent equipment log as `heads={shot_key: head_id}` and measured outlines as `outlines={head_id: survey}` to `write_inventory`. The optional `surveys.json` preserves those inputs. Each survey gives a `head_id`, nonempty measurement reference `source`, ordered simple polygon `vertices_mm` and nonnegative `uncertainty_mm` covering measurement and registration uncertainty. Register the face perimeter in the strike frame first. Both use a shared origin, positive toward toe and high, in millimetres. An equipment label such as Driver cannot establish this mapping.

[The classifier](../vision/face_outline.py) reports unknown when an observation or matching survey is absent, edge within the uncertainty band on either side, otherwise inside or outside. This is a projected point check. A ball can contact an edge or another surface. A curved head requires a documented mapping to the plane. Validate against independent strike marks with the exact head before changing contact behavior.

Run the synthetic checks, including the equipment example, without any private files.

```sh
python -m unittest tests.test_impact_sources tests.test_face_outline tests.test_impact_dataset
```
