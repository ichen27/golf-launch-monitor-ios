# Score Dimple measurements

This is the descriptive scorer for the [measurement standard](MEASUREMENT-STANDARD.md). It checks the declared roster and return contract. It cannot certify the independence of reference labels, identify omitted events outside the roster, reproduce model training or calculate release decisions. Use the [locked scorer](LAUNCH-BENCHMARK.md) for launch-v1 rates and paired intervals.

## Try it without recordings

Use stable Rust from the repository root.

```sh
D=examples/measurement
cargo run --locked --manifest-path rust/ios-tools/Cargo.toml -- measurement-score "$D/roster.json" "$D/returns.json"
cargo test --locked --manifest-path rust/ios-tools/Cargo.toml --lib measurement
```

The [toy roster](../examples/measurement/roster.json) and [returns](../examples/measurement/returns.json) have two strikes and one quiet control. One launch passes exactly on the limits and one is missing. Only one strike has contact labels. Its inferred contact passes, with **zero image-supported contact readings**. All inputs are invented.

## Files and pairing

Keep labels outside inference. The scorer accepts two JSON objects and an optional baseline return file. Supply one dataset, version, evaluation mode, split and stage at a time. The [run card](../examples/measurement/RUN.md) links each run ID to the exact frozen sources and input bytes.

| Common key | Meaning |
| --- | --- |
| `schema` | Integer 1 |
| `dataset`, `version` | Nonempty strings identifying the exact roster revision |
| `mode` | `numeric` simulated observations, `rendered` synthetic pixels, `replay` recorded video processed offline, or `live` original phone returns |
| `split` | `dev` or `test`. Reserve test for a frozen submission. |
| `stage` | `raw` before acceptance filters, `gated` after filters, or `saved` capture-time snapshot |
| `rows` | One object per `event_id` and `view` pair. Views are `behind`, `trail`, `lead`, `close`. |

Only the evaluator's roster adds `family_id`, `kind` (strike or control), `ball` (regulation or foam) and `reference` to each pair. Optional `club`, `scene` and `shape` support slicing. Use canonical numeric fields from the standard. Leave out unavailable labels. Controls have an empty reference object. Shared physical labels must agree across views. A raw synchronized measurement may still be flagged. Record pairing and label quality in the private log, predeclare exclusions and show a sensitivity analysis separately.

Each prediction file adds a top-level `run` identifier. Rows contain only the pair, `values`, an optional `reason` and optional live-only boolean `triggered` when independently known. Each value carries a finite number and its source, for example `{"club_mph":{"value":78,"source":"image"}}`. Reserve `optical` for spin and `projected` for `projected_face_deg` and `edge_mm`. Omit missing values. Require a short non-identifying reason for every incomplete launch, including quiet controls. Missing processes, duplicate rows and missing files invalidate the run. Never relabel a crashed inference job as a camera rejection.

```sh
cargo run --locked --manifest-path rust/ios-tools/Cargo.toml -- \
  measurement-score private/roster.json private/candidate.json --baseline private/current.json --by club --by scene
```

Run each model separately for its full report. Add `--baseline` to see read gains and losses and errors on identical returned pairs, plus joint pass gains and losses including abstentions. Modes, splits, stages, versions and event sets must match. Always check input hashes in the run card. The scorer's `roster_sha256` covers the **evaluation** document, including labels, with sorted object keys and original row order. Never pass this document to inference.

## Read the results

- Each panel keeps a single camera and ball type. Report field `reads / strikes` and `references / strikes` independently. `paired.n` is their intersection. Signed bias is prediction minus reference. MAE and p95 use absolute errors in each field's units. Spin axis and face-to-path residuals wrap to [−180°, 180°). Inspect `by_source` for evidence coverage. Derived fields inherit the limitations of both inputs.
- Joint limits are inclusive on the same strike. Launch requires **3 mph speed and 1.5° each for elevation and direction**. Contact requires **5 mm on each axis**. Spin requires **300 rpm and 5° axis**. These are diagnostics. Club delivery reports individual errors without a new pass threshold.
- For each joint test, `passed + outside + no_read = references`. Report `passed / references` with `missing_reference` and total strikes. Missing labels are unscorable. A no-read on a labelled attempt fails. `supported_passed` counts only joint results with relevant image or optical evidence on every component. Use the same reference denominator. Never interpret a zero denominator as zero error.
- Controls are separate. Check complete false launches and spin returns plus `any_read` for partial or club-only outputs. A club can move on a whiff. Trigger counts apply only to the `known` subset. Zero known triggers provides no information about live sensitivity.

## Use existing runs

For [paired development renders](PAIRED-CAMERAS.md), run after the three native runners finish. Supply a fresh output directory. The adapter writes the roster, predictions and score. It maps native `mph` to `ball_mph` and `toe_mm` to `lateral_mm` by name.

```sh
cargo run --locked --manifest-path rust/lead/Cargo.toml -- measurement-splits --paired-roster "$OUT/render/roster.json" --paired-assets --require-hashes
cargo run --locked --manifest-path rust/ios-tools/Cargo.toml --features archived-fixtures -- measurement-replay "$OUT/render" "$OUT/results" "$OUT/measurements" --run native-1
```

The archived development run reproduced the following counts. Each view has 500 strikes and 50 whiffs with zero false launches. All 1,650 NPZ digests were distinct within this archive. The 550 events represent 500 families. This is aligned synthetic replay with raw estimates. Only Behind supplied physical contact estimates in these files. All returned spin values were inferred.

| View | Complete launch | Launch passes | Club speed returned | Club speed with image support | Contact passes | Spin passes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Behind | 494 | 409 | 494 | 494 | 242 | 149 |
| Standard Trail | 500 | 494 | 369 | 368 | No returns | 23 |
| Lead | 228 | 221 | 196 | 196 | No returns | 38 |

The historical Trail runner lacks the angular uncertainty fields. Its 369 raw path and attack readings have unknown support in this comparison. Lead edge coordinates remain projections. Close needs its own calibrated panel.

For regulation [saved phone comparisons](MEASUREMENT-SAVED.md), export the blind shot index and join with an independent roster. Keep [shared model candidate evaluation](SHARED-VALIDATION.md), [trigger checks](CAMERA-FIELD-CHECK.md) and [flight scoring](FIELD-STUDY.md) separate. A saved comparison can be absent even when a shot was captured.
