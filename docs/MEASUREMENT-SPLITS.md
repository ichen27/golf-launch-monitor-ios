# Check measurement splits before fitting

Make one private JSONL inventory for every source used for training, candidate selection or evaluation. Include pretraining and calibration data when available. Check them **together** from the repository root before generating crops or tuning thresholds. The basic check uses the standard Python library. It exits nonzero on a violation.

```sh
python -m vision.measurement_splits private/train.jsonl private/dev.jsonl private/test.jsonl
```

For a runnable example using invented IDs, try the following.

```sh
sample=$(mktemp)
cat > "$sample" <<'JSONL'
{"dataset":"swing","version":"v1","event_id":"a","family_id":"f1","split":"train","modality":"numeric","seed":100}
{"dataset":"swing","version":"v1","event_id":"a","family_id":"f1","split":"train","modality":"rendered","view":"behind","seed":200}
{"dataset":"study","version":"v1","event_id":"b","family_id":"f2","split":"dev","modality":"phone","view":"close","day":"2026-03-10","participant_id":"p1","venue_id":"v1"}
{"dataset":"study","version":"v1","event_id":"c","family_id":"f3","split":"test","modality":"phone","view":"trail","day":"2026-03-11","participant_id":"p2","venue_id":"v2"}
JSONL
python -m vision.measurement_splits "$sample"
rm "$sample"
```

Expect four rows, three events and three families. Changing the last venue to `v1` must fail.

## Row contract

One row describes one variant of one input. Use stable pseudonyms across **all** sources and versions. Only include these fields. Store labels, personal data, raw paths, recordings and sealed answer keys separately.

| Field | Rule |
| --- | --- |
| `dataset`, `version` | Required nonempty strings identifying the source and its revision. |
| `event_id` | One physical or simulated attempt across views, crops and variants. Reusing the same event with different family or phone metadata fails. |
| `family_id` | Group related attempts sharing an underlying swing or simulated state, including corresponding controls, resamples and rerenders. Never split an event or family. |
| `split` | `train` for fitting, `dev` for selection, `test` for frozen evaluation. Map field development and holdout to `dev` and `test`. |
| `modality` | `numeric` for simulated numbers, `rendered` for simulated camera inputs, `phone` for captured camera inputs. |
| `view` | Required for camera rows only. Use `behind`, `trail`, `lead` or `close`. |
| `variant` | Optional string distinguishing multiple transformations of the same event, modality and view. Duplicate rows fail. |
| `asset_sha256` | Optional 64-digit hexadecimal SHA-256 of the input bytes. Use `--require-hashes` to reject any row without a digest, across all supplied sources. A repeated digest fails even within one split. |
| `seed` | Required nonnegative integer for synthetic rows only. Use the simulation or render seed. No seed may cross splits. Reserve [8,000,000, 9,000,000) for development and [10,000,000, 11,000,000) for test per the [launch benchmark](LAUNCH-BENCHMARK.md). |
| `day` | Required local recording date for every phone row, in `YYYY-MM-DD`. Keep entire recording days together. |
| `session_id`, `participant_id`, `venue_id` | Phone only. Use `--holdout-session`, `--holdout-participant` or `--holdout-venue` to require complete IDs and disjoint groups. Any phone test row automatically requires disjoint participants and venues on **all** phone rows per the [field study](FIELD-STUDY.md). |

Historical phone replay with unknown players or venues can be checked as development alone. If those data informed model selection, missing IDs prevent a claim that a new phone test is independent.

## Paired development example

Use the full development roster produced by [paired_render](../vision/paired_render.py). The adapter projects only the attempt ID, family and render seed into the three planned camera views. Supply training inventories in the same invocation to catch overlap.

```sh
python -m vision.measurement_splits --paired-roster private/paired/roster.json
```

The full spin-pilot-v1 run yielded 1,650 planned development rows, 550 events and 500 families. The schedule-only command has zero asset hashes. It cannot establish that the clips exist or that another inventory is independent.

When the full render is available, hash the actual assets before fitting or scoring.

```sh
python -m vision.measurement_splits --paired-roster private/paired/roster.json --paired-assets --require-hashes
```

`--paired-assets` streams the bytes of `data/000/Behind.npz`, `Trail.npz`, and `Lead.npz` through `data/549/` next to the roster. It uses the zero-based **roster position**, including controls. Keep the original roster order. Missing files or duplicate bytes fail the check. Expect 1,650 hashed assets for the paired run alone. A digest covers the entire archive and cannot validate its contents or alignment to the roster.

Save the result with the model run. The manifest digest covers the input rows in order with sorted JSON keys. Record the command as well, including holdout options. Compare hash coverage with row count. The checker trusts supplied IDs, dates and JSONL digests. It cannot detect undisclosed data, mismatched identities or visually similar clips with different bytes. Only the paired asset and detector checks read asset files. No mode runs inference. Keep a separate complete attempt log including no-triggers and controls for scoring.


## Check the BallNet training files

Use the vision environment and the same two directories passed to [BallNet training](../vision/detect.py). This additional preflight calls the existing full-frame coverage validator and compares the SHA-256 of every consumed NPZ, including supplemental files, against the exact set of `train` rows. List each consumed file once. An extra, missing, changed or duplicated training file fails. The trainer itself still supports historical workflows, so run this check on the immutable input snapshot before fitting.

```sh
python -m vision.measurement_splits private/ballnet.jsonl private/dev.jsonl private/test.jsonl --detector-train private/video/train private/coverage --require-hashes
```

For a broader lineage check include pretraining, upstream models and other sources in a second combined inventory without `--detector-train`. Verify the supplied identities against the source logs. Byte hashes cannot detect re-encoded copies.

### Recorded monitor observations

Use `modality=monitor` for a recorded launch monitor event. Supply a recording
day and the same known session, participant and venue identifiers as the paired
phone observation. Use the same event and family IDs for both. A monitor row
has neither a camera view nor a simulation seed. Recording-day and holdout
checks apply across modalities. Unknown players or venues preclude test claims.
