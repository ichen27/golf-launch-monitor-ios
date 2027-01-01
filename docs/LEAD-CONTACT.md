# Estimating strike location from a Lead replay

`contact-predict` is an offline Rust diagnostic for the reviewed 1× Lead horizontal take. It asks where the stationary ball would touch a moving face **if** contact was on that plane. A positive horizontal coordinate is toward the toe. A positive vertical coordinate is toward the top of the face. Both coordinates are in millimeters from the estimated face center.

No phone behavior changes. The projection cannot identify a hosel, shaft, crown or edge hit. It preserves signed offsets beyond the rim, missing attempts and an unknown physical surface. Keep the [wide strike observations](LEAD-STRIKES.md) alongside these estimates.

## Reproduction

Use the [Main recording and build](LEAD-MAIN.md#offline-reproduction) with the [version 2 replay](LEAD-IMPACT-REPLAY.md). Set `TRACKS` to its `tracks.json`. Use a fresh directory and a separate scoring step.

```sh
mkdir comparison
"$b" contact-predict "$FIELD" "$TRACKS" comparison/predictions.json
"$b" contact-score comparison/predictions.json "$REPORT" comparison/scored.json
```

The first command checks the recording and camera sidecars, frame clock, address and track lengths. It sees only the reviewed image data. Save the prediction digest before scoring. The scorer checks both the frozen replay digest and the earlier Main archive report (`REPORT`, the original `score-archive` output). It matches the complete shot inventory by ID. Raw frames, review annotations, per-shot outputs and reference reports are private.

## From camera pixels to a face plane

1. Extrapolate the earliest short moving-ball segments to the resting position in the image. Weight each intercept by its miss distance and time span. Interpolate the tracked head between the two exposures bracketing that time. A missing bracket gives no read. The event is a departure-time proxy. Ball deformation and first physical contact are unresolved.
2. Record the apparent radius across the ball streak using opposing image edges. This is a diagnostic. The resting ball supplies scale. The moving radius does not independently establish depth.
3. Fit an approximate moving rim across exposures around the event. Compare inner and outer brightness against later background samples. Mask the ball. Require moving edge support in at least two exposures and use a visible shaft line, where available, to constrain the hosel. A repeated dark patch and motion select a broad head or blade proxy. Search a limited yaw and loft grid, keeping the same orientation and offset over the short interval.
4. Project the tangent point of a 42.67 mm sphere with the calibrated pinhole camera. Estimate toe and height from the projected separation to the face center using local face axes. Allow more horizontal image uncertainty at higher speed. Regularize the two offsets toward zero with 20 mm and 12 mm scales. The regularization matters most when both axes project along similar image directions.

The rim, toe, heel, leading edge, top and hosel in `template_px` are fitted locations. Their individual visibility and the true dimensions of each club are unknown. The shape priors use approximate half-widths of 42 and 48 mm, half-heights of 24 and 23 mm, and visible-body offsets of 6 and 44 mm respectively. These are assumptions for a blade and broad head. The two camera tracks undergo the same procedure. The timing sensitivity check shifts the center by ±0.5 ms of local velocity while holding the fitted pose fixed.

## Dec 20 results

Predictions were frozen before comparison and reproduced on a second native replay. All 32 swings yielded conditional estimates. Only 21 have paired TrackMan coordinates. The 11 unscored swings remain in the output. A comparison with the earlier learned model has only 17 common pairs. The error is Euclidean distance on the face plane. Axis errors below are absolute errors averaged separately.

| Input and method | Pairs | Mean, mm | Median, mm | Within 5 mm | Within 10 mm |
| --- | ---: | ---: | ---: | ---: | ---: |
| Projected rim with updated tracks | 21 | 14.99 | 13.77 | 1 | 4 |
| Same fit with previous tracks | 21 | 21.72 | 14.52 | 2 | 6 |
| Always center | 21 | 16.98 | 16.09 | 0 | 6 |
| Updated on common learned pairs | 17 | 14.50 | 12.95 | 1 | 4 |
| Earlier frozen learned model | 17 | 16.86 | 17.00 | 2 | 2 |
| Always center on common learned pairs | 17 | 15.55 | 14.84 | 0 | 5 |

On 21 pairs the updated model had 11.57 mm heel-to-toe error and 7.21 mm vertical error. Mean signed errors were +2.75 mm toward the toe and +3.00 mm high. The 90th percentile distance fell from 57.58 to 26.01 mm. The updated tracks were closer on only 10/21 and **fewer** reads met the 10 mm tolerance. Three large corrections account for more than the entire net reduction in mean error. The updated fit beat center on 12/21 and the learned estimate on 10/17. Better mean accuracy does not justify a precise impact dot.

A fixed-pose shift of 0.5 ms along the observed club velocity moved the estimate by a median 4.8 mm across 32 swings. That is a sensitivity check, not an error bar. The fit found a qualifying shaft segment in 64/112 exposures across 22 swings. A missing shaft segment leaves the rim without that constraint.

The image tracker was developed on this one take. Timing and address are reviewed, the mount carried a warning, readout is unmeasured and the comparison has no labels for which physical part was hit. TrackMan agreement is distinct from direct validation. For a new test, record actual club dimensions and an independent strike mark per attempt. Include edge and shaft hits, keep missing shots and freeze the new session before inspecting labels.
