# Clubhead tracking through ball departure

The Rust `impact-replay` command draws a blue trail for the clubhead, white for the ball and a green ring around the original address position. A circle follows the current estimate. Dashes connect short gaps and mark the transition from address to the first ball observation. The trail can remain after a marker disappears. Missing samples stay empty in the data.

This is an offline visual diagnostic for the physical 1× Lead horizontal camera. It uses the original 1920 × 1080 recording at nominal 240 fps. The replay crops at native pixel scale. It requires no physical shaft markings or 3D pose solve. It does require a reviewed departure window and ball location. It leaves the phone app, existing ball detections, launch estimates and strike estimates unchanged.

## What changed

The earlier club track supplied incoming landmarks for delivery estimation. It often stopped as the head approached the ball. Here the objective is to keep following the approximate center of the visible head in the image.

1. Match the saved detections to the checked [Main recording](LEAD-MAIN.md#offline-reproduction) by shot, camera, address, exact timestamps and trigger. Estimate incoming speed from consecutive horizontal displacements ending at least two frames before marked departure.
2. Search the original luma images on both sides of departure. Suppress the ball region and compare each candidate with the temporal median of three distant frames. Look for a moving patch, short metal reflections and nearby shaft motion. A second score handles broader, darker heads with central reflections.
3. Keep competing paths and penalize sharp changes in velocity. Use only the incoming positions as hints. The three central club detections from the previous tracker never enter this fit. Each new point needs local image support. The path can skip a frame and reacquire the head.
4. Preserve the old and new positions independently. Frames 11, 12 and 13 are the exposure before, at and after **marked ball departure**. Actual first contact may be between exposures. A projected crossing cannot establish a contact location on the face.

## One-session check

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

Development used the even-numbered swings for comparisons with the marks (44 scorable frames, 9.9 px mean). On the other half the mean was 11.9 px over 39 scorable frames. Both halves came from the same previously viewed take, with a mount warning. This is exploratory evidence. An independent test needs other setups, club finishes, lighting, unassisted event timing and new reference marks. The search assumes motion to the right in this view and uses later frames to estimate the background. The white ball track retains existing errors, including cases where it follows part of the club. Never use these overlays alone to infer speeds, angles, spin or the contacted surface.

## Reproduce with authorized inputs

Use the [Lead build, field input and frozen replay instructions](LEAD-MAIN.md#offline-reproduction). Set `FONT` to a readable local TrueType font. FFmpeg with libx264 is required. Choose a new output directory.

```sh
"$b" impact-replay "$FIELD" "$RUN/predictions.json" "$FONT" "$RUN/impact"
```

The directory contains a five-second H.264 MP4 per swing and `tracks.json`. Each movie shows 16 consecutive source exposures (−6 through +9) at four exposures per second with a final one-second hold. The club search covers −7 through +7. The last two exposures provide extra ball flight with the existing blue trail. A fixed crop can also hide a point outside the replay while the full image still contains it.

In the JSON, `previous_px`, `club_px` and `ball_px` are indexed exactly like `frame_times_s`. Positions are original sensor pixels from the upper left. A null means no point was provided. The signed time is relative to the reviewed marker. The output includes the input digest and coverage counts. Keep the film, tracks, annotations and replays private. The aggregate results above are the shareable record.
