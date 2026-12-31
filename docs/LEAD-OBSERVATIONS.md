# What the Lead camera can tell us about a shot

The [1× Main pipeline](LEAD-MAIN.md) now preserves the approach, impact neighborhood and early ball flight in offline Rust reports. This is a measurement and evaluation change. The four predictors use the same inputs and weights as before. The phone still runs its own capture and inference path.

See [clubhead tracking through ball departure](LEAD-IMPACT-REPLAY.md) for visual replays and the 32-swing check. See [strike location and off-face review](LEAD-STRIKES.md) for coordinates, manual notes, native contact frames and checks against the complete club mesh.

## Reading a shot

Start with `prediction.observations` in a burst report or `shots[id].marked.observations` in replay. The schema is `lead-main-observations-v1`. Null means unsupported. A missing strike offset must never become a center strike.

| Question | Evidence | Limitation |
| --- | --- | --- |
| What moved in the image? | Original `ball_track` and `club_track` give time, x, y, size channel and score. `image.motion` gives frame pairs, row times, displacement and image velocity. | The club size channel can be zero. Image x goes right and y goes down. Only adjacent frames near 240 fps support these differences. |
| Can we see the ball clearly? | `image.ball.frames` records accepted contours, apparent center, minor and major diameters, elongation, orientation and possible markings. | Blur, lighting and viewing angle affect size. An elongated outline does not establish compression. |
| Can we see it rotate? | `image.ball.rotations` requires distinct interior marks with consistent motion over three consecutive views. | Relative rotation assumes a sphere viewed through a pinhole camera. No physical spin rate or axis is assigned from this diagnostic. |
| Can we see the club? | `image.club.frames` records the moving outline, bounding box, spans, centroid, principal axis and right edge when supported. It also records a shaft line, projected lean, midpoint deviation and adjacent-frame angular rate. | An edge can include shadow. It cannot identify which end is the toe or recover groove direction, face pose or physical shaft flex. |
| When did impact happen? | `contact_window` gives the last club observation before estimated impact and the first ball observation after it. | The gap is a sampling interval. At 240 fps frames are about 4.17 ms apart. The contact duration remains unknown. |
| At what angles did they move? | `geometry` gives the fitted 3D trajectory, velocity, inclination, direction, residuals and inliers at observation times. | The club fit uses a regularized approach arc and depends on the ball-derived impact time. Motion outside the clip is unknown. |
| How fragile is that fit? | `geometry_leave_one_frame_out` removes a whole exposure from both tracks, refits and counts successes and maximum changes among surviving fits. | A consistent calibration error or a wrong arc assumption can survive every omission. These are sensitivity measurements. |

The setup preserves the camera model, resting ball and frame times. The frame clock is relative to the trigger. Where available, row timing is applied once. The top-level `impact_s` uses the recording clock, while `estimates.impact_relative_to_trigger_s` uses the trigger clock. Ball launch and club delivery use forward, target-right and up from the resting ball. Attack angle is positive up. Club path at impact is the horizontal direction of the club velocity, positive right of target. Launch angle and launch direction use the ball velocity. For a velocity `(f,r,u)` these are `atan2(u, hypot(f,r))` and `atan2(r,f)`.

The [solver](../rust/lead/src/solve.rs) assumes a short flight with nominal lift and drag and a downswing radius prior of 1.36 m. The [learned corrections](../rust/lead/src/fusion.rs) produce the final ball and club speeds, directions, inclinations and impact timing when sufficient evidence survives. Face angle, dynamic loft, strike offsets and spin rely on learned relationships. Face to path subtracts path from face angle. Smash factor divides ball speed by club speed. Flight simulation still needs environmental inputs. This clip alone cannot validate carry, lateral landing, wind or turf response.

## Real replay against TrackMan

The frozen two-distance Main model was replayed on 32 marked swings from one December 20 take. The take records a mount change warning. Row readout and residual distortion were unmeasured. This tests offline estimation with a supplied event. It does not evaluate the automatic trigger or a new day. All 32 attempts are included. The older 80 Ultra Wide swings are separate.

A read is a returned estimate. A pair also has a reference for that field. Errors are mean absolute differences within pairs. The geometry column uses exactly the same paired swings as the final column. A dash means there is no independent geometric output.

| Metric | Reads / 32 | References / 32 | Pairs | Geometry error | Final error |
| --- | ---: | ---: | ---: | ---: | ---: |
| Ball speed, mph | 25 | 32 | 25 | 2.52 | 2.43 |
| Launch angle, ° | 25 | 32 | 25 | 0.71 | 0.71 |
| Launch direction, ° | 25 | 32 | 25 | 1.67 | 1.68 |
| Club speed, mph | 24 | 28 | 22 | 7.17 | 5.72 |
| Attack angle, ° | 24 | 22 | 18 | 6.08 | 6.26 |
| Club path, ° | 24 | 22 | 18 | 3.35 | 3.73 |
| Face angle, ° | 24 | 20 | 16 | — | 4.54 |
| Dynamic loft, ° | 24 | 20 | 16 | — | 5.75 |
| Face to path, ° | 24 | 20 | 16 | — | 5.03 |
| Strike toward toe, mm | 24 | 21 | 17 | — | 13.42 |
| Strike height, mm | 24 | 21 | 17 | — | 8.09 |
| Smash factor | 24 | 28 | 22 | — | 0.12 |
| Spin rate, rpm | 24 | 32 | 24 | — | 1,302 |
| Spin axis, ° | 24 | 22 | 18 | — | 15.26 |

The signed attack-angle bias was −6.01° before correction and −6.26° afterwards. Removing one exposure changed the raw angle by at most 0.87° across the 25 fits. Stable fits can still be wrong. Do not apply a constant adjustment from this take. Check the tracking point, impact geometry and target alignment on independent setups.

The spin comparison uses `tm_spin_rpm` and `tm_spin_axis_deg`. One reference for each has a reduced-accuracy flag. Excluding just that property gives 1,275 rpm on 23 pairs and 15.92° on 17 pairs. These are monitor comparisons, without independent rotation truth.

The new image diagnostics accepted 339/414 ball contours on 31/32 swings, 112/242 head outlines on 29/32, and 75/242 shaft lines on 22/32. Fourteen swings had consecutive shaft views for a projected rate. No swing passed the optical rotation check. These counts describe support among tracker proposals. They do not measure landmark accuracy.

## Generated views

Use `label-geometry` to export the separate [synthetic labels](../rust/lead/src/observations/truth.rs). They include metric positions and image projections of the reference point, impact material point, face perimeter, heel, toe, top, leading edge, hosel, shaft and grip. Frame velocities and local face axes come from the rigid stage. At impact the delivery is checked against the generator's centered one-frame difference. Per-frame tangents use finer quarter-frame samples. Projection into the image bounds does not prove visibility. The labels do not model club flex, ball compression or visible spin texture.

Both existing collections exported 274 projections each, or 20,276 frame records in total. These are camera variants of related motions. Preserve source groups, splits and diagnostic flags. In each set 145 train and 39 development entries were eligible, with 90 additional diagnostics. The number of rendered clips is much smaller.

The two-distance freeze uses 18 rendered training clips and 18 model-selection clips. The latter use an exact synthetic resting ball and camera setup, instantaneous Storm pixels and no sensor warp. They are development comparisons with known calibration. The ball and club target flags set the denominators. A club target does not independently establish shaft visibility.

| Camera | Development clips | Contour center error | Minor diameter bias | Projected shaft line error | Attack angle error | Club path error |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Standard | 12 | 0.26 px on 66/69 | −4.36 px on 66/69 | 0.38° on 46/51 | 5.05° on 12/12 | 2.24° on 12/12 |
| Closer | 6 | 0.34 px on 24/26 | −5.79 px on 24/26 | 0.23° on 17/20 | 4.96° on 6/6 | 3.32° on 6/6 |

Keep the new diameter diagnostic out of the depth estimate until its bias is understood.

The `geometry_control` block asks how much error would remain with exact 2D club points. It reuses ball detections, selected times, scores, calibration and the same solver. It keeps eligible club frames where both points project inside the image, then compares the detected pixel, the projected reference point and the projected material point that strikes the ball. Only clips where all three geometry fits succeed contribute to paired errors. The last two use known simulation answers and are isolated from predictions. A residual can reflect the arc, the reference convention, the time of contact or the assumed contact location.

## Reproduction

Build the Rust binary and prepare the private inputs using the [Main instructions](LEAD-MAIN.md#offline-reproduction). Set `MODEL` to the frozen model directory, `RUN` to the standard or near run containing `scenes` and `captures`, and `OUT` to a fresh directory. Repeat the synthetic steps separately for each mount.

```sh
mkdir "$OUT"
"$b" label-geometry "$RUN/scenes" "$OUT/projected"
"$b" observe-scenes "$MODEL" "$RUN" "$OUT/development.json"
"$b" replay "$MODEL" "$FIELD" "$OUT/predictions.json"
"$b" score "$MATCHES" "$BASELINE" "$OUT/predictions.json" "$OUT/report.json"
```

For new native bursts, use `lead burst MODEL STRIKE_DIRECTORY NEW_JSON`. No scoring file is needed. Historical scoring checks the two pinned archive digests and reads targets after prediction. Inspect `flight_features` for raw, final, paired and quality-filtered scores. Replay outputs and generated labels contain private data. Keep them out of Git. Reproduce the public tests with `cargo test --locked -j 2 --manifest-path rust/lead/Cargo.toml`.
