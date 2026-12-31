# Validate shared impact on held-out phone shots

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

Use this offline scorer to check a frozen model against independent measurements from the **same physical strikes**. It reads a local CSV and the selected `shot.json` files. It does no training, inference or networking. Keep the recordings, roster and reports private.

## Collect and pair

1. Freeze the app build, shared model and scoring rules. Reserve complete recording days unseen during development, including all camera views of each swing. Keep plain and marked regulation balls in separate rosters. Record the device, setup, lighting, club and reference instrument for each panel.
2. Start an attempt log before hitting. Give each swing an anonymous ID. Log every intended attempt for each camera, including missed triggers, rejected captures, whiffs and reference failures. Pair devices by a synchronized clock or independent event log. Pair before inspecting predicted values.
3. Copy the app’s `Documents/SwingScope/<UUID>/shot.json` files locally, preserving the uppercase UUID folders. Match each saved shot by ID. Leave `shot_id` blank when no shot was saved. Keep the row even when neither device returned a reading.
4. Use measured, unnormalized spin from the independent instrument. For optional club and strike fields, use independently observed labels with matching coordinates. Leave unsupported, estimated or missing references blank. Never substitute an app estimate, simulated flight, optical check or zero for a missing label.

## Reference CSV

The required header is `attempt_id,view,shot_id,spin_rpm,axis_deg`. This illustrative roster adds the optional `outcome` column. Its UUID is a placeholder.

```csv
attempt_id,view,shot_id,spin_rpm,axis_deg,outcome
s01,lead,21842A63-A315-4325-8A23-3CF51F362E71,4120,-2.1,strike
s02,lead,,3800,1.4,strike
s03,lead,,,,strike
s04,lead,,,,whiff
```

- Use `behind`, `trail` (standard Trail), `lead` or `close` (close Trail). An attempt ID can occur once per view. A saved shot UUID can occur only once in the file.
- `outcome` defaults to `strike` when the column is omitted. Use `whiff` with empty measurements for a swing that missed the ball. A missed trigger on a real strike still counts as a strike.
- Spin rate is in rpm. Axis is in signed degrees from −180 to 180, positive right.
- Optional columns are `club_mph`, `path_deg`, `attack_deg`, `face_deg`, `loft_deg`, `lateral_mm` and `height_mm`. Path and face are relative to target, right positive. Attack is positive up. Use dynamic loft and face-center offsets, positive toward the toe and above center.

## Run locally

Run the Rust scorer from the repository root.

```sh
cargo run --locked --manifest-path rust/ios-tools/Cargo.toml -- \
  validate-shared private/SwingScope private/attempts.csv > private/report.json
```

Add `--flight` to compare the flight actually saved in `rangeFlight` with the original spin. In this mode the candidate column includes the camera fallback when the shared estimate was withheld. The status counts separate shared flights, camera flights, missing traces and unavailable evidence. Rows without a shared snapshot remain outside the comparison. Motion-only proposals never count as played. The scorer rejects inconsistent launch or spin values for a selected shot and mixed calibration IDs. Without this option, candidate still means the base network's independent proposal.

Add `--details` for signed residuals by attempt ID. The scorer rejects demo shots, unresolved UUIDs, inconsistent views, duplicate pairings and mixed model IDs. A saved candidate requires a model ID. No-reads can lack one. The roster defines the denominator, so reconcile its counts against the original log.

## Read the report

Each view has a separate summary. `status` counts missing shots, saved shots without shared impact data and saved comparisons. `candidate` scores the saved `sharedImpact.candidate`. `recorded` scores the original `sharedImpact.spin`. Check `recorded_sources` for optical versus estimated readings. The separate Behind optical check and raw camera inputs never fill missing predictions.

- `return_rate` and `passes_per_strike` use all strikes, including no-reads. Missing references cannot earn a pass. Check `spin_references` before interpreting this conservative rate. Whiffs have separate false-read counts.
- `pairs` counts returned predictions with corresponding references. A [joint pass](HORIZONTAL-CHECKS.md) requires errors within **300 rpm and 5°** on the same shot. `strict_passes` requires both errors strictly below 100 rpm and 1°. `contact` counts pairs with both strike coordinates and passes within 5 mm on each axis.
- `common` compares only the identical subset with both spin predictions and both spin references. Within this section rates use that subset. `gained` and `lost` count joint passes added and lost versus recorded spin. Check both these matched results and overall coverage.
- Each field reports signed mean error (`bias`, prediction minus reference), mean absolute error and the 90th percentile of absolute error. Axis residuals wrap to [−180°, 180°). Missing pairs yield null errors. `delivery` scores optional candidate fields individually.

For each optional delivery reference, `confidence_by_field` groups weighted, image-supported measurements below 0.75 and at or above 0.75. Compare `observed` error across groups to check whether the higher weights really indicate better inputs. Compare `paired_observed` with `paired_candidate` within a group to check whether adjustments helped on the same shots. Unweighted legacy readings, projections with a different origin and inferred fields are excluded. The grouping threshold is for reporting only.

The CLI tests use synthetic metadata. They verify scoring logic only. Report physical measurements separately by held-out panel and describe reference failures and sample sizes before claiming an improvement.

## Frozen three-camera development check

Follow [the camera replay](PAIRED-CAMERAS.md), then run the following with the two private model JSON paths and a new output folder.

```sh
cargo run --locked --manifest-path rust/ios-tools/Cargo.toml --features archived-fixtures -- \
  paired-spin-review "$OUT/render" "$OUT/results" "$V1" "$V2" "$OUT/review"
```

The December 17 replay compares the original camera estimates with v1 and v2. All three see the same returned launch per view. The shared models use selected equipment from camera setup and never see camera spin. The comparison preserves explicit projection tags and drops launch-only club estimates. The Mac adapter lacks the app's full image-quality metadata. It uses nominal weights and any available speed error. Standard Trail provides reliable speed only because this archive lacks both angular error scales. The original estimates are the camera-specific controls. Close uses a separate calibration and has no paired result here.

A pass needs spin within 300 rpm and axis within 5° together. Each row has 500 strikes. Each model returned zero spin predictions on 50 whiffs per view. Common counts require all three predictions. Model columns are ordered camera, v1, v2.

| View | Returned | Passes out of 500 | Common reads | Common passes |
| --- | --- | --- | ---: | --- |
| Behind | 494 / 494 / 494 | 149 / 63 / 95 | 494 | 149 / 63 / 95 |
| Standard Trail | 474 / 500 / 491 | 23 / 32 / 44 | 467 | 23 / 29 / 42 |
| Lead | 227 / 228 / 228 | 38 / 27 / 39 | 227 | 38 / 27 / 39 |

V2 regresses Behind. Trail still misses the joint target on most swings and Lead gains only one common pass. Keep candidates in review. The complete camera diagnostics, configured model IDs and independent synchronized phone references are required for the next comparison. These development families are unsuitable for a final promotion decision.

### Calibration controls

On identical Behind tracks the primary geometric fit passed 372 strikes, the centers-only fit passed 368 and the calibrated camera estimate passed 409. Using centers alone gained 36 and lost 40. All six no-reads passed setup and returned no track. The archive cannot distinguish an internal track rejection from a missing detection in those cases.

On fixed Lead observations, raw geometry passed 109 strikes. Substituting renderer scan duration, nominal projected diameter or both yielded 151, 207 and 212 respectively. These are privileged calibration controls. The existing camera path passed 221 without those substitutions. Under the short exposure control 209 prior misses became passes, 51 became inaccurate and 21 previous passes were lost. Indoor passes rose from 67 to 207 out of 250 and outdoor passes from 154 to 208 out of 250. Scenes differ between indoor and outdoor groups. Only the shutter comparison is paired.
