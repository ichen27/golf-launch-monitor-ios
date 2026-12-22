# Real camera benchmark for continuous detection

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

Keep historical replay and the prospective field test separate. The replay checks the temporal detector when given a previously saved ball position. Only a new, independently counted recording session can measure continuous capture from a cold start with automatic placement.

## Historical replay

The two development visits contain 32 Behind and 61 Trail clips with prior optical annotations. The recorded setting under every ball was 0 mm. This says nothing about the actual physical tee height. The views were filmed on different days and cannot be paired shot by shot. Two short high-angle grayscale excerpts used in older work lack the required camera geometry and timing for a Lead recording. The other general phone videos had already been used for setup development. None is a fresh test.

The input unit is an entire recorded movie in presentation order. Reset the model between movies. Start at the first available frame. Do not pad either end, align a window to the strike, or stop at a known impact. Preserve any gaps in the original timestamps. A control means no struck departure was visible before the movie ended. A saved clip can start after setup or end early, and there is no independent record of idle hours or unsaved attempts.

Use the project Python environment with FFmpeg and FFprobe. Put the following two files in a new private directory.

- `source.jsonl` follows the [split contract](MEASUREMENT-SPLITS.md). Supply one hashed, development-only phone movie per family. Reuse previous event, family, day and session identifiers. Include this inventory with the other sources in the combined split check before extraction or fitting.
- `recipe.json` contains one object per movie in a JSON array. Each object supplies `family`, `view`, a private absolute movie `path`, an opaque output `file` of 24 random lowercase hexadecimal characters plus `.npz`, a saved `setup` pair of x and y in raw 960 × 540 coordinates and a `times` list of acquisition timestamps in seconds. Keep impact labels and annotations elsewhere. Match each setup to the movie at acquisition.

```sh
python -m vision.temporal_real "$PRIVATE"
python -m vision.measurement_splits "$PRIVATE/source.jsonl" "$PRIVATE/inventory.jsonl" \
  --holdout-session --require-hashes
python -m unittest discover -s tests -p 'test_temporal_real.py'
```

The decoder verifies the source hashes and compares the acquisition clock with movie presentation timestamps, allowing microsecond rounding. Behind uses a fixed 300 × 300 sensor crop and a clockwise turn. Trail uses 384 × 384 with no rotation. Both are area-resampled to 192 × 192 pixels. The saved position maps to roughly (96, 108) Behind or (90, 114) Trail. These nominal scales put a typical resting ball near 14 pixels in diameter. The crop applies to every frame, including any frames before the app acquired the ball. This makes the comparison conditional on the original setup. It cannot validate the initial ball search or automatic camera arming.

Only supply the files in `inputs/` to inference. Each contains `pixels` as an unpadded uint8 RGB array of shape [frames, 192, 192, 3] and `times` as elapsed seconds from frame zero. The output inventory and diagnostics record hashes, crop bounds, durations and gap counts. Freeze predictions before joining the independently stored optical brackets. Evaluate every strike including no-reads and keep controls separate. A last-stationary to first-moving bracket measures visible motion, with uncertainty about actual contact. Report the physical timing target only when an independent synchronized reference exists.

## Prospective field panel

Create an empty private reservation from the current club picker. Run from the repository root with Node available.

```sh
python -m vision.temporal_real --reserve "$FIELD"
```

The new directory contains a checksummed `slots.csv`, its `reservation.json`, and header-only `attempts.csv` and `sessions.csv` logs. Each of 39 labels has six planned situations in Behind, Trail and Lead. The 702 coverage slots represent **zero collected observations**. They describe desired coverage. Repeat situations across people, surfaces, lighting and separate visits before drawing conclusions. Report any missing or infeasible combinations.

- Include a ground strike, a shot with measured tee clearance, a strike with a deliberate clubhead obstruction, a practice pass, a whiff and a setup disturbance. Vary coverage duration, tee clearance and delays between attempts. In each situation log what actually happened, including unexpected strikes and false triggers. Keep separate session records for monitored idle seconds and unsolicited triggers.
- Follow the [field checklist](CAMERA-FIELD-CHECK.md). Start the independent attempt log before arming. Use unique event and family IDs, as distinct from coverage slots. For synchronized cameras use one event ID per physical swing. Separate single-phone visits require separate event IDs. Preserve every miss, even with no movie. Record height as the gap under the ball. Log sensor exposure and timing, dropped frames, optical visibility, actual device latency, reference clock alignment and measurement quality alongside the session records.
- Keep the reference key outside inference. Use a synchronized independent camera for contact timing and a unique launch monitor measurement ID for raw ball readings. Record missing values explicitly. A model-derived estimate is not an independent reference.
- Freeze the roster, software, thresholds, predictions and scoring plan before reading outcomes. Compare all known exposures by participant, venue, day, session, family, event and file digest using the [split checker](MEASUREMENT-SPLITS.md). Historical movies lack verified participant and venue IDs. Unless disjointness is established, label the field results as development. Never assign invented identities to pass a check.
- Report trigger recall among all independently observed strikes, false triggers per monitored idle hour, timing coverage, error in milliseconds and frames, flight returns and scoring separately by view and club. Use the [measurement scorer](MEASUREMENT-SCORE.md) for returned launch metrics. Preserve partial and missing references. No estimate is available from an empty panel.

## Score matched temporal events

Call `vision.temporal_benchmark.summarize(rows, mode="rendered", split="test")` after freezing predictions and matching them to the independent roster. For the historical panel above use `mode="replay", split="dev"`. Use `mode="live"` only for a complete, prospectively logged session. This function evaluates the supplied matches. It cannot find an omitted attempt, infer a missing label or prove the independence of a data source.

Supply one dictionary per attempt and camera, including every miss and control.

| Field | Meaning |
| --- | --- |
| `event_id`, `family_id`, `club`, `view` | Stable private identifiers, selected label and camera name. Use one event across synchronized views. |
| `kind`, `tee_mm` | One of `strike`, `practice`, `whiff` or `control`. Record clearance under the ball in mm. For historical clips the only available value is the saved app setting. |
| `detected`, `extra` | Boolean for a matched strike or first control alarm. Count any additional unmatched triggers as a nonnegative integer. Each alarm belongs to one row. |
| `frame_error` | Signed estimated minus reference frame, in sensor frames. Leave null for no-read, missing reference or control. For an optical interval, declare whether residuals are to its nearest edge, with zero inside. Never present these as contact-time ground truth. |
| `duration_s` | Non-overlapping monitored seconds for this row in this view. Divide a shared recording into disjoint segments, including controls and gaps between attempts, so each monitored second counts once. |
| `reference`, `readings` | Optional numeric regulation-ball references and gated readings from the [measurement contract](MEASUREMENT-SCORE.md). Supply either the values map or an object with `values` and optional `reason`. Leave out unavailable fields. |

The `measurement` result preserves the standard scorer’s per-view error, source and evidence counts. The temporal summary includes `overall`, `by_view`, `by_club`, `by_tee` and `by_view_club[view][club]`. Tee bands are ground (0), low (over 0 through 34), medium (over 34 through 68) and high (over 68 through 102 mm). Multiview summaries count event-view observations. Use `events` and `families` for distinct totals and inspect each view separately before comparing models.

- `recall` is detected strikes divided by all strikes. `false_triggers` adds alarms on controls to all extra triggers. `false_per_hour` divides by monitored camera-hours. This rate is unavailable on the selected historical movies. A short synthetic panel without false alarms cannot establish a low field alarm rate.
- `timing` reports the count of measured residuals, signed bias, mean absolute error (MAE) and 95th percentile absolute error, all in native frames. Timing coverage and the fraction within one frame use **every strike** as their denominator. `launch.coverage` counts complete gated speed, elevation and direction readings over every strike. `fields` reports references, reads, paired counts and conditional errors separately.
- The seven engineering goals are at least 99% recall, fewer than one false trigger per monitored hour, at most one frame timing MAE, at least 95% complete launch coverage, and MAE at most 2 mph for ball speed, 1.5° for elevation and 500 rpm for spin. These are descriptive goals. They do not change the measurement scorer’s joint limits or certify deployment. `targets` uses true or false for a measured comparison and null when unassessed. Timing and physical MAE goals require a paired error on every strike. Returning no launch leaves coverage at zero when strikes exist.
- For each rendered view, `family_rates` gives 95% Wilson intervals for three binary family outcomes. The first two ask whether every strike was detected or every strike was timed within one frame, excluding families without strikes. The third asks whether any false trigger occurred, including all families. These estimate family outcomes and should not be attached to individual shot recall. The historical visits cannot support independent family intervals.
