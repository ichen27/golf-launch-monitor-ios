# Clubhead tracking through ball departure

The Rust `impact-replay` command draws a blue trail for the clubhead, white for the ball and a green ring around the original address position. A circle follows the current estimate. Dashes connect short gaps and mark the transition from address to the first ball observation. The trail can remain after a marker disappears. Missing samples stay empty in the data.

This is an offline visual diagnostic for the physical 1× Lead horizontal camera. It uses the original 1920 × 1080 recording at nominal 240 fps. The replay crops at native pixel scale. It requires no physical shaft markings or 3D pose solve. It does require a reviewed departure window and ball location. It leaves the phone app, saved inputs, launch estimates and strike estimates unchanged.

Use the [strike location diagnostic](LEAD-CONTACT.md) to compare the same face-plane calculation on both sets of tracks. It reports millimeters on the paired panel separately from the pixel overlay check.

The [swing measurement replay](LEAD-OVERLAY.md) adds a projected ground grid, straight reference, shaft, speeds, delivery angles and a strike crosshair to the same tracks.

## Comparing the two tracks

The left panel replays the [earlier tracker](https://github.com/ichen27/physics-informed-ml-golf-sim/pull/216). The right panel uses the same exposure and crop with two changes.

* Detect the departing ball independently of the club and previous ball track. Look for bright moving regions against later frames. Check their size and shape at the apparent scale of the resting ball, allowing for a motion streak. Follow a rightward sequence consistent with the starting position and camera timestamps. Require at least two observations. When the blade and ball overlap, use later motion to constrain a second search for the visible circular edge. Leave unsupported frames empty.
* Mask the new ball locations when searching for the head. Near a narrow head, look for a pair of short reflections on the moving metal. Recenter toward the body only if the pattern recurs with a similar offset in a nearby frame. Otherwise keep the original path estimate from that search. A single reflection near the shaft can be misleading.

Both steps use image processing and hand-tuned thresholds. The target is the approximate center of the visible clubhead, which can move relative to the hosel as the face turns. Neither the center of mass nor the strike point is measured.

### Same-session comparison

The previous tracks matched the frozen earlier run for all 32 swings. The table counts estimates within half the resting ball diameter of a visual center in the original image. A missing estimate counts as a miss. A ball radius is a coarse replay tolerance.

| Target | Reviewed frames | Previous | Updated |
| --- | ---: | ---: | ---: |
| Clubhead, clear | 36 | 35 | 36 |
| Clubhead, partial | 47 | 44 | 47 |
| Ball, clear and moving | 100 | 87 | 100 |
| Ball, partial or near contact | 41 | 16 | 29 |

The clubhead has a point in all three central exposures on 32/32 swings in both runs. The mean distance from a mark fell from 10.8 to 6.4 px on the 83 scorable frames. Thirteen more were too ambiguous to score.

Ball marks were made without viewing the predictions. The review covered five exposures per swing, from one before marked departure to three after. All 32 swings contributed clear marks. Of the 160 reviewed frames, eight showed a resting ball and eleven were outside the review crop. Neither group enters the table. Neither tracker reported motion on the eight resting frames. All twelve remaining gaps in the partial group occur one exposure before marked departure.

On the same 96 clear ball frames where both versions returned a point, mean error fell from 17.8 to 3.2 px. This gain comes from avoiding large misses. On the 87 already within tolerance, the mean went from 3.0 to 3.2 px. The visual marks themselves have several pixels of uncertainty, especially during overlap.

These swings informed development. They come from one previously reviewed take with a mount warning. They cannot establish accuracy on new recordings. Check another session with independent timing and fresh marks before using the tracks for physical measurements.

## Earlier clubhead baseline

The earlier club track supplied incoming landmarks for delivery estimation. It often stopped as the head approached the ball. Here the objective is to keep following the approximate center of the visible head in the image.

1. Match the saved detections to the checked [Main recording](LEAD-MAIN.md#offline-reproduction) by shot, camera, address, exact timestamps and trigger. Estimate incoming speed from consecutive horizontal displacements ending at least two frames before marked departure.
2. Search the original luma images on both sides of departure. Suppress the ball region and compare each candidate with the temporal median of three distant frames. Look for a moving patch, short metal reflections and nearby shaft motion. A second score handles broader, darker heads with central reflections.
3. Keep competing paths and penalize sharp changes in velocity. Use only the incoming positions as hints. The three central club detections from the previous tracker never enter this fit. Each new point needs local image support. The path can skip a frame and reacquire the head.
4. Preserve the old and new positions independently. Frames 11, 12 and 13 are the exposure before, at and after **marked ball departure**. Actual first contact may be between exposures. A projected crossing cannot establish a contact location on the face.

### Baseline results

On the same 32 reviewed swings, the following counts measure the availability of an image position. The old points and the new visual centers can represent different places on the head.

| Club point present | Previous | New |
| --- | ---: | ---: |
| One exposure before departure | 9/32 | 32/32 |
| At marked departure | 4/32 | 32/32 |
| One exposure after departure | 1/32 | 32/32 |
| All three exposures | 1/32 | 32/32 |
| All five exposures from −2 through +2 | 0/32 | 32/32 |

A separate visual review marked approximate centers of the visible metal head, excluding the shaft, on unannotated native crops before seeing the new paths. Distance here is Euclidean error in sensor pixels. The scale check counts estimates within one **projected ball radius** of a rough visual mark. This tolerance is for judging the overlay and says nothing about millimeter accuracy on the clubface.

| Visibility | Frames | Mean separation | Within one ball radius |
| --- | ---: | ---: | ---: |
| Clear | 36 | 10.6 px | 35/36 |
| Partial | 47 | 11.0 px | 44/47 |
| Too ambiguous to mark | 13 | Unknown | Unknown |
| All scorable | 83 | 10.8 px | 79/83 |

Of the 27 swings with three scorable frames, 24 passed that distance check in all three. Four swings had no scorable center in the three frames. One had two. Errors include following the hosel during overlap. Even a continuous track can follow the wrong feature.

Development used the even-numbered swings for comparisons with the marks (44 scorable frames, 9.9 px mean). On the other half the mean was 11.9 px over 39 scorable frames. Both halves came from the same previously viewed take, with a mount warning. This is exploratory evidence. An independent test needs other setups, club finishes, lighting, unassisted event timing and new reference marks. The search assumes motion to the right in this view and uses later frames to estimate the background. The baseline white ball track retains existing errors, including cases where it follows part of the club. Never use these overlays alone to infer speeds, angles, spin or the contacted surface.

## Reproduce with authorized inputs

Use the [Lead build, field input and frozen replay instructions](LEAD-MAIN.md#offline-reproduction). Set `FONT` to a readable local TrueType font. FFmpeg with libx264 is required. Choose a new output directory.

```sh
"$b" impact-replay "$FIELD" "$RUN/predictions.json" "$FONT" "$RUN/impact"
```

The directory contains two five-second H.264 files per swing and `tracks.json`. Use `compare-<id>.mp4` for synchronized panels and `shot-<id>.mp4` for the updated overlay alone. Each movie shows 16 consecutive source exposures (−6 through +9) at four exposures per second with a final one-second hold. The club search covers −7 through +7. The last two exposures provide extra ball flight with the existing blue trail. A fixed crop can also hide a point outside the replay while the full image still contains it.

In `lead-impact-replay-v2`, `previous_px` preserves the original incoming club proposals. The left panel uses `before_club_px` and `before_ball_px`. The right uses `club_px` and `ball_px`. All are indexed exactly like `frame_times_s`. Positions are original sensor pixels from the upper left. A null means no point was provided. The signed time is relative to the reviewed marker. The output includes the input digest and coverage counts. Keep the film, tracks, annotations and replays private. The aggregate results above are the shareable record.
