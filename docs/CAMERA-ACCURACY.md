# Improving the three camera views

This is an offline comparison of a **camera system** on calibrated, regulation-ball impact windows. The original native predictions stay intact. The candidate refits launch geometry, then applies small corrections trained separately for each view. No changes ship to live capture, gameplay or saved records.

## What changed

| View | Change before calibration | Required information |
| --- | --- | --- |
| [Behind](BEHIND-ACCURACY.md) | Fit impact time and velocity to observed centers and diameters with a short-flight aerodynamic model. Downweight partial or uncertain observations. | Fixed station, native motion record, camera pose, crop, sensor timing and the original estimated spin. Center-only and launch-fallback branches bypass calibration. |
| [Standard Trail](TRAIL-GEOMETRY.md) | Refit the existing track with speed-dependent lift and drag, including diameter and robust center errors. | Two-marker pinhole setup, valid timestamps and a supported track. Distorted lenses stay on the original geometric fit. |
| [Lead](LEAD-ACCURACY.md) | When a launch is absent, find motion streaks and fit their projected flight. Keep the original exposure. | A detected resting ball, fixed 58° square mount, measured height, tee height and rolling readout. The last three are extra setup inputs relative to native Lead. |

The [separate off-station diagnostic](BEHIND-ACCURACY.md#separate-off-station-speed-check) is excluded from this comparison. It requires separate physical testing. New Lead launches alone supply no club, contact or spin evidence.

## Training and selection

- Use the [measurement protocol](MEASUREMENT-STANDARD.md). The original [paired camera panel](PAIRED-CAMERAS.md) remains development data. Generate a new `camera-accuracy-v1` training panel and a separate confirmation panel. Each contains 500 swing families plus 50 matched whiffs, with Behind, standard Trail and Lead views. New engine streams use different keys and nonoverlapping render seed ranges. The same simulated dynamics, renderer and mount assumptions appear in all three panels.
- Freeze the camera packs and native runners. Use the same selected club, original frame window and trial lighting for each before/after comparison. Keep the evaluator's event files, true trajectory, requested settings and reference labels outside prediction. Preserve the original order of every camera packet.
- The [residual model](../vision/camera_calibration.py) fits a robust linear regression per returned field using measured quantities, availability flags, selected club properties, interaction terms and native camera diagnostics. Behind includes a second fit available in the Mac runner. Each head learns the difference from the geometric estimate. Standardize on training only, bound feature extrapolation and cap the change in physical units. Preserve source, missing values, optical spin and projections. This does not add an independent detector for unobserved club or impact quantities.
- Require 80 training and 80 development observations per field. On development compare ridge penalties 5, 50 and 500 with half or full correction against no change. Require at least 1.5% lower MAE, at most 5% higher p95 absolute error and no fewer individual successes where there is a tolerance. Revert a group of corrections if joint successes decline from geometry alone on development. This rule does not guarantee gains on other data.
- Freeze one model before evaluating the reserved returns. Count every strike and control. Compare joint success on all strikes and MAE on common reads. Intervals use 10,000 paired bootstrap resamples of whole swing families with seed 27. The study has exactly one strike per family per view. Intervals exclude variation from training, camera setup and transfer to real phones.

## Reproduce privately

Use the Python vision environment, Node and paired native prerequisites in [the original replay instructions](PAIRED-CAMERAS.md). Run from the repository root. Use a new private study directory and retain the development run. Allow around 12 GB for the two additional panels. On shared machines queue heavy generation and replay jobs. Keep camera packs, fitted coefficients and per-shot records private.

```sh
# OUT points to a completed standard paired camera run with render, results and native.
A="$OUT/accuracy"
mkdir -p "$A/dev"
ln -s "$OUT/render/data" "$A/dev/data"
ln -s "$OUT/render/roster.json" "$A/dev/roster.json"
ln -s "$OUT/results" "$A/dev/results"

for split in train test; do
  python -m vision.paired_render "$A/$split" --workers 2 --calibration-split "$split"
  python -m vision.paired_native "$A/$split/data" "$OUT/native" "$A/$split/results"
done
for split in train dev test; do
  python -m vision.camera_study geometry "$A/$split"
done
python -m vision.camera_study fit "$A/train" "$A/dev" "$A/model.json"
python -m vision.camera_study compare "$A/train" "$A/dev" "$A/model.json" "$A/development"
shasum -a 256 "$A/model.json"
python -m vision.camera_study compare "$A/train" "$A/dev" "$A/model.json" "$A/reserved" --test "$A/test"
```

The study checks grouped membership and hashes the input archives before fitting. The comparison rechecks the training and development inventory, camera setup files, native responses and refits. It checks the combined inventory for test overlap before scoring. Save all five output files together. The [scorecard](MEASUREMENT-SCORE.md) explains the paired fields in `score.json`. Use `baseline.json` for the original readings. The comparison is specific to these runners. Launch benchmark v1 withholds selected club and uses different camera inputs, including lens distortion. This experiment cannot replace the [four locked panels](LAUNCH-BENCHMARK.md) or establish a new benchmark score.

```sh
python -m unittest tests.test_behind_geometry tests.test_behind_speed tests.test_trail_geometry tests.test_lead_recovery tests.test_camera_calibration
node --test course/engine/spin-pilot.test.js
```

## Frozen comparison on unseen simulated swings

The [complete error table](../examples/measurement/camera-accuracy-v1.csv) includes development and test results, units, available pairs, signed bias, MAE and 95th percentile absolute error. Intervals describe candidate minus baseline MAE on common reads. Negative favors the candidate. Intervals apply to measured fields only. Derived smash and face-to-path omit intervals.

Each camera saw the same 500 new regulation strikes and 50 matched whiffs. Compare the frozen native runner with the entire candidate, including the learned corrections. All six runs recorded zero false launches on the 50 whiffs. They bypass parts of live triggering. Numbers below are from the confirmation panel only.

| Camera | Launch reads | Launch passes | Gained / lost | Paired 95% change in percentage points | Spin passes |
| --- | ---: | ---: | ---: | ---: | ---: |
| Behind | 494 → 494 | 413 → 451 | 49 / 11 | +4.6 to +10.6 | 155 → 153 |
| Trail | 500 → 500 | 497 → 500 | 3 / 0 | 0.0 to +1.4 | 31 → 87 |
| Lead | 221 → 500 | 213 → 493 | 280 / 0 | +51.6 to +60.4 | 30 → 53 |

Launch success requires all three errors within 3 mph and 1.5° on each angle. All joint counts include no-reads. Estimated spin requires both 300 rpm and 5° axis. No spin was observed optically. Trail's launch success interval includes zero despite lower errors. Behind spin success changed by −0.4 points with a 95% interval from −2.2 to +1.4. Its spin-axis p95 rose from 10.69° to 11.08° and face-to-path p95 from 3.40° to 3.43°. Keep those regressions visible.

| Camera | Common launch n | Ball speed MAE, mph | Club n | Club speed MAE, mph | Path MAE, degrees | Spin n | Spin rate MAE, rpm |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Behind | 494 | 1.82 → 1.32 | 494 | 1.89 → 1.66 | 1.16 → 1.03 | 494 | 441 → 441 |
| Trail | 500 | 1.07 → 0.25 | 299 | 4.92 → 1.73 | 5.13 → 2.18 | 468 | 1,149 → 487 |
| Lead | 221 | 0.85 → 0.83 | 200 | 2.46 → 1.98 | 3.35 → 2.55 | 219 | 651 → 460 |

The 500 Lead launch readings averaged 0.43 mph error. A comparison with the original 221 on their own would confound accuracy with coverage. The largest gain was rescuing missing tracks. The geometry-only fallback preserves original readings. The subsequent learned correction can change them. Trail angles remain raw estimates because the underlying runner lacks their uncertainty fields. The candidate keeps the original camera evidence flags.

No Behind contact correction met the development rule. Of 500 strikes, 494 had a contact estimate and 221 met ±5 mm on both axes before and after. Lateral and vertical errors averaged 4.36 and 3.77 mm. Neither side view returned comparable face coordinates. Behind passed launch, spin and contact together on 69 strikes, up from 63. There is substantial remaining error even on this simulation.

## Run record

The native baseline used the original 4528d6a app sources and signed camera resources described in the [development replay](PAIRED-CAMERAS.md). Geometry and calibration code are in this revision. The training and development inventory contained 3,300 unique archives. The combined check covered 4,950 unique archives, 1,650 events and 1,500 families. The SHA-256 values below identify this private run. File hashes can differ across regenerated archives because they cover file bytes.

- Combined manifest `50b39df08ab0cc260ee903e8d046630c8c8eaa601968a93735cb87d81701895b`
- Frozen model `7f5a9fc24a8074acd34049ad3d82acebcc162110348411db6923e938bb0b7210`

The earlier 500 development swings passed launch on 409 → 444 Behind, 494 → 500 Trail and 221 → 491 Lead. Keep these numbers separate from the confirmation panel. Future tuning on the confirmation results requires fresh reserved events. The next step is a synchronized phone study with measured setup, independently marked face contact, independent launch and spin references, missed captures and control motion. Camera pack parity, lighting, uncalibrated pose, clutter, runtime and thermal cost still need testing on that hardware.
