# Does the visible club improve portrait predictions?

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

Open **Sessions → Clips → Play swing → Motion** and tap the shaft and wrist readout. For a qualifying regulation swing with launch-inferred delivery, the sheet compares the original analysis with two experimental estimates. The shot, stored analysis and gameplay trajectory stay unchanged. Nothing runs during live capture.

## How an estimate qualifies

1. Require the normal 240 fps portrait analysis and a valid 16-frame impact window. The ball must have a launch and the approaching club and departing ball must support a contact time. Whiffs cannot become launches.
2. Use the five observed head centers from six to two frames before nominal impact. All five must precede the estimated contact. On at least two of these same frames, a detected shaft must point from the head toward the visible grip. Its extended center line must pass within 1.5 apparent ball diameters of the head and 2.1 of the grip. The grip and head help locate the shaft, so the checks share evidence.
3. Project the five points using the calibrated camera, tee height and scan timing. Run the frozen [club delivery network](PORTRAIT-CLUB-DELIVERY.md). Adjust only attack angle and horizontal strike offset. Clip the difference from the original reading to ±5° and ±8 mm, then apply 75% of that difference. These limits constrain large corrections. Strike location remains an inference.
4. A separate **Earlier range data** section can show club speed, dynamic loft and spin rate from the [historical model](../rust/lead/src/portrait/history.rs). Require the identical recorded launch and agreement between the two club speed estimates within the larger of 10 mph and 20% of the historical estimate. Limit changes to 12 mph, 7° and 1,800 rpm. This gate is a heuristic. The clubhead network does not directly measure spin or replace the speed reading.
5. Preserve the original whenever a required input is unavailable. No alternate face, path, strike height, spin axis or ball launch is inferred. Foam and horizontal analyses are untouched.

## Frozen replay comparison

This is a retrospective study of one previously inspected TrackMan visit. Of 18 attempts, 17 have video. For each of four folds, the locator was adapted using only other swings. The [motion tracker](PORTRAIT-CLUB.md) filled in when that locator abstained. Recomputed shaft, wrist and contact observations used those same held-out approaches. All 17 matched the original square-zone clock, address, impact frame, ball trace and launch values. The 17-shot production locator was fitted on these clips and is excluded from this table.

Motion returned 14 alternatives and the range section qualified on 13. The unflagged panel retained 15 shots, with 13 and 12 alternatives respectively. It omits one uncertain pairing and one reference flagged by TrackMan. Use the original value on abstentions and exclude missing references per metric. Each cell shows mean absolute error before and after. Wins and losses count changed errors across all paired clips.

| Measurement | Source | All available | Unflagged | Wins / losses |
| --- | --- | ---: | ---: | ---: |
| Attack angle, degrees | Motion | 5.95 → 4.67 (9) | 5.68 → 4.24 (8) | 6 / 1 |
| Horizontal strike, mm | Motion | 13.33 → 12.04 (17) | 11.83 → 10.77 (15) | 9 / 5 |
| Club speed, mph | Range | 4.63 → 3.40 (14) | 4.25 → 2.93 (13) | 8 / 2 |
| Dynamic loft, degrees | Range | 3.76 → 3.12 (17) | 3.69 → 3.06 (15) | 10 / 3 |
| Spin rate, rpm | Range | 1,212 → 864 (17) | 1,072 → 768 (15) | 9 / 4 |

To check whether one unusually good swing explained a gain, remove each labeled shot in turn and recompute the paired mean absolute errors without refitting. All five gains remained positive in both panels. In the full panel the remaining reductions ranged from 1.03° to 1.65° for attack, 1.00 to 1.75 mm for strike, 0.90 to 1.44 mph for speed, 0.39° to 0.77° for loft and 285 to 418 rpm for spin. These ranges describe sensitivity to one observation in this visit. They cannot predict accuracy for a new golfer.

Eleven recorded club selections differed from recollection. No retrospective club selection replacements were made. Some of the largest improvements also come from the existing earlier-range model. That model used 283 shots for fitting and 112 for development, preceding this session. This comparison cannot establish transfer to a new date, golfer, camera placement or set of clubs.

Using the alternative spin in the shared engine raised carry error from 8.60 to 9.13 yards and mean first-landing miss from 13.60 to 13.98 yards. On the unflagged subset those changed from 8.24 to 8.45 and 12.02 to 12.23 yards respectively. A separate trial scaling spin by the change in the sine of spin loft improved synthetic development results but worsened carry on archived footage. Neither trial changes gameplay. The camera still has 4.06 mph ball speed error, 2.20° elevation error and 3.53° direction error on the full set.

## Synthetic check of the numerical correction

Use the portrait station bursts and native baseline from [the station study](PORTRAIT-ACCURACY.md). Use the first 12 station fields before any experimental residual. Run the short-crop club tracker against the same input IDs with the same calibrated camera. No full-body data exists in these 192-row crops. This comparison assumes the video evidence checks would pass and tests only the numerical correction on launch-inferred readings with five visible head positions. It does not evaluate trigger, contact, pose or shaft coverage. No launch estimator changed.

Development contained 500 strikes and 50 whiffs. The baseline read 498 strikes. On 34 eligible approaches the development blend selection used the [residual weight rule](../rust/lead/src/portrait/residual.rs), including the 90th percentile check. Freeze both weights before opening test labels. The 800 test strikes and 80 whiffs share no families with the 4,920 club-model fitting and development families. There were 795 readings, five missed strikes and no launches on whiffs.

| Test subset | Attack MAE | Horizontal strike MAE |
| --- | ---: | ---: |
| 65 eligible approaches | 1.22° → 0.99° | 6.71 → 5.54 mm |
| All 795 readings with fallback | 1.36° → 1.34° | 5.96 → 5.87 mm |

The earlier-range model was a poor match for rendered shots. Across 62 eligible test readings speed error increased from 2.13 to 3.97 mph, loft error from 1.10° to 1.47° and spin error from 404 to 945 rpm. Keep this comparison separate from the primary motion estimates. Test on new [field visits](PORTRAIT-FIELD.md) before changing shot or flight scores.

## Reproduce a private evaluation

Add the frozen ClubDelivery.json export described in [club delivery](PORTRAIT-CLUB-DELIVERY.md) to the private PORTRAIT_MODEL_DIR containing the usual portrait models and PortraitZone.bin. This run used delivery SHA-256 `79dc9054e9bc9e94e4dc1b138474c3592b12e6cc84600627b2b88095d51ef01e`. Optional historical estimates come from the capture analysis and require PortraitShadow.bin when analyzing the clip. Keep all fitted files, videos and per-shot data private.

On the Mac, place a copy of that model directory at private/motion/Portrait. Freeze one JSON object per line in observations.jsonl. Each contains the decoded capture.json object under `clip`, the corresponding PortraitAnalysis under `analysis` and the SwingMotion result under `motion`. For a cross-fitted evaluation, replace the approach with that fold's prediction **before** tracking the extended head path and reading SwingMotion. Use the same clip ID, zone address, timestamps and frame as the baseline. Omit analysis on a no-read and motion when tracking fails. The [reference file](PORTRAIT-ATTRIBUTION.md#reproduce-privately) stays outside this step. The audit reads no answers or raw movies.

```sh
D=private/motion
bash iOS/Tools/motion-audit.sh "$D/motion-audit"
"$D/motion-audit" < "$D/observations.jsonl" > "$D/frozen.jsonl"
lead portrait-motion-score --prediction "$D/frozen.jsonl" \
  --answers "$D/pairs.json" --flight "$D/Portrait/Flight.json" --output "$D/score.json"
cargo test --locked --manifest-path rust/lead/Cargo.toml flight_calibration::portrait::
```

The score file must be new. The evaluator validates the date, reference IDs, complete clip set, and which fields each method may change. Run SwingDeliveryTests and SwingPredictionTests alongside the [motion tests](SWING-MOTION.md#validation).
