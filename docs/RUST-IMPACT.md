# Fit and replay Lead horizontal physics in Rust

Use `rust/lead` for new TrackMan imports, grouped impact comparisons, generation fits and Lead scene generation. These commands use Rust throughout. All fitted files, source paths, launch references, replay output and generated scenes belong in a private directory outside the checkout. The executable refuses existing output files and directories.

## Build and check

Use current stable Rust with Cargo and rustfmt. Run from the repository root. The public tests use synthetic deliveries and require no TrackMan account, model weights or graphics hardware.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml impact::
cargo build --release --locked --manifest-path rust/lead/Cargo.toml --bin lead
export PATH="${CARGO_TARGET_DIR:-$PWD/rust/lead/target}/release:$PATH"
```

The [synthetic fixture](../rust/lead/tests/fixtures/clubhead-v1.json) contains 28 training observations and the original single-shot responses from [the earlier solver](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/3183e89). It exercises eleven fits per head. Separate tests require exact single vs batch answers, independence from labels and dates, and exact round trips for Rust-fitted states. Independent optimizers use physical-unit tolerances. The kernel sums observations in a fixed order. Missing inputs, unsupported hands and non-target clubs retain a row with a missing prediction.

## Prepare a private split

Set `RUN` to an existing private working directory and `PATHS` to the ordered source list described in the [inventory guide](IMPACT-EVIDENCE.md). Each export must occur once. The example assumes the first later date is December 20, 2026. Choose this boundary before fitting a new dataset.

```sh
lead evidence "$PATHS" "$RUN/evidence"
lead verify-evidence "$RUN/evidence"
SHOTS="$RUN/evidence/shots.jsonl"
lead split "$SHOTS" 2026-12-20 "$RUN/folds.json"
lead fit-impact "$SHOTS" "$RUN/folds.json" clubhead tsi3 speed "$RUN/driver.json"
lead predict-impact "$RUN/driver.json" "$SHOTS" "$RUN/driver-predictions.jsonl"
```

`split` groups whole dates into at most 24 development folds. Fold −1 contains every attempt from the transfer boundary onward. `fit-impact` pools the earlier folds and leaves −1 out. Each training row must have a complete impact mask and supported right-handed delivery. Its bundle records both input hashes, row counts and the number of unsupported right-handed training candidates. A hand-edited split must still contain at least one later date, and every transfer date must come after the training dates. Inference accepts one JSON object per line with `hand`, `club` and the seven [delivery fields](../rust/lead/src/source.rs). It discards all other inputs. Each output line maps variant names to either null or five values in order, speed in mph, elevation and direction in degrees, spin in rpm and axis in degrees. Scoring training rows cannot establish transfer accuracy.

| Family | Head | Variant examples | Number of fits |
| --- | --- | --- | --- |
| [equipment](EQUIPMENT-IMPACT.md) | reference | specimen, pooled_response | 8 |
| [clubhead](CLUBHEADS.md) | tsi3, stealth_plus, pro241 | profile, restrained, speed | 11 per head |
| [response](CONTACT-RESPONSE.md) | tsi3, stealth_plus, pro241 | combined, residual, residual_load | 10 per head |

Use `all` in the variant position to fit every variant for one family and head. The driver heads represent alternative scenarios on identical observations.

## Replay a frozen comparison

Use an existing private hybrid reference with its trusted manifest SHA-256, recorded independently when the reference was frozen. Set `REF` to its directory and `PIN` to that digest. The archive must contain matching raw and normalized source exports, evidence, choices, folds, and the original impact and air controls. Keep new dates in a separate run.

```sh
for family in equipment clubhead response; do
  lead impact-study "$family" "$SHOTS" "$PATHS" "$REF" "$PIN" "$RUN/$family"
done
```

The [loader](../rust/lead/src/impact/study.rs) checks the manifest, every recorded output, source order, shot identity, dates and folds before fitting. Raw and normalized measurements join by source and row. Warnings can disable a flight target without changing the original launch. Development fits exclude the whole validation fold. Each family writes development, frozen, transfer, folds and manifest JSON files. Only the response comparison selects variants and writes choices. The archived flight control is shared on transfer. First-landing error includes both forward and lateral miss. Normalized landing remains a simulator target.

## Score a later date

Keep the previous generation fit untouched. Put only new exports in `NEW_PATHS`. Create a separate inventory and evaluate it before adding the new measurements to your training inputs.

```sh
lead evidence "$NEW_PATHS" "$RUN/new-recordings"
lead score-new "$PREVIOUS_FIT" "$RUN/new-recordings" "$RUN/new-report.json"
```

The [scorer](../rust/lead/src/impact/prospective.rs) checks the receipt and source hashes and rejects any date on or before the inclusive training cutoff. It compares the generic control, speed correction and chosen response on the same observations. The air law stays frozen. A new date after model selection can measure generalization. Replaying a familiar historical date is a regression check.

## Fit scenes

Score new dates with the previous frozen models first. Use the following command only for synthetic generation. It fits all eligible history through the named recording date, including previously evaluated dates. It keeps a separate velocity-only extension with masked spin, fits air on normalized launches and fits ground on eligible landings with totals.

```sh
lead fit-scenes "$RUN/evidence" "$PATHS" 2026-12-22 "$RUN/response/choices.json" "$RUN/scene-fit"
lead generate "$SHOTS" "$RUN/folds.json" "$RUN/scene-fit" "$PILOT" "$PACKAGE" "$RUN/scenes"
```

The scene command needs the original, verified camera pilot and private coupled motion package described in [Lead deliveries](LEAD-DELIVERIES.md). The pilot supplies camera and rig templates. Newly computed launch, trajectories and labels are bound to the new fit digest. The archive's exploratory fit used combined for both driver scenarios and residual_load for the iron. The development-selected drivers used residual. Record which choice file was used. Inspect every diagnostic before training. Generated OpenUSD stages do not constitute rendered, approved detector data.

## Reproduction checks and limits

With the matching private archives available, set `LEAD_EVIDENCE` to the evidence workspace and `LEAD_RUNS` to its runs directory. Run the impact checks including the private fixtures.

```sh
cargo test --release --locked --manifest-path rust/lead/Cargo.toml --lib impact:: -- --include-ignored
```

The original seven exports reproduced the same 1,879 serialized attempts. The comparison used 275 supported complete training swings and 103 later swings. The matched studies retained model choices and coverage. Across 285 head, stage and variant summaries, overall landing MAE differed from the archived results by less than 0.00008 yd. A few counts of improved dates changed where numerical rounding broke near-ties. The independent stress checks cover the original sample counts and ranges with a different deterministic random sequence. On 553 fitted flights, the largest carry change was under 0.00002 yd. Holding archived air fixed, the largest rollout change was below 0.000001 yd. These comparisons establish numerical agreement on historical data. They do not validate new equipment, turf, radar measurements or live camera accuracy.

## Migration boundary

The [pre-migration snapshot](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/0efa2cd) retains the original studies. Existing Python callers still include the earlier pilot and renderer integrations, other vision and architecture studies, iOS packaging utilities and CI. The repository-wide checks still run legacy tests. Keep those callers covered while replacing them in Rust. Avoid adding Python adapters. For each remaining entry point, compare inputs, coverage and failure behavior, move consumers and tests together, then retire the old implementation once dependents have moved.
