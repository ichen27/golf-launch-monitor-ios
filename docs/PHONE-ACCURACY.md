# Checking single-camera shot accuracy

Use the [iPhone setup instructions](../iOS/README.md) to collect swings. Retain every attempt, including triggers without a shot, missed triggers and shots without a valid fit. Keep the phone still, verify the target independently and log changes of lens, capture format, lighting, ball, tee and club. Match shots by timestamps before comparing metrics. A virtual landing point is a simulator reference. Field validation requires measured landings.

## What changes in the app

1. A guided sweep estimates signed row readout. A moving straight edge has a static tilt plus a skew proportional to its velocity. The app matches left and right sweeps in the same image regions. It needs at least four regions with support in both directions. The fitted setting is per camera and format. Frame rate alone cannot establish the readout.
2. The automatic recorder continues collecting compressed frames during analysis. Consecutive clips may overlap. Each new departure requires a fresh placement. An older watch cannot score against a new turn. The bounded queue pauses with a warning on overload. A new physical swing is still required to check sustained device performance.
3. Mat aim is parallel to the marked edge. Screen aim is perpendicular to a level edge. There is no constant direction adjustment. A regulation ball's outline can estimate lens height with a known tee height. Neither the screen nor the outline establishes its own real-world accuracy.
4. For a regulation shot in screen mode, automatic high-speed analysis can save a separate contrast result in review. It checks a short burst from the same video, so the two methods share camera errors. A comparison requires at least nine observations and a median center reprojection error below one analysis pixel. For automatic regulation driver shots at 240 fps the [driver recovery rule](#driver-launch-recovery) can promote a contrast fit. The older offline gate below uses a different residual and has no scoring authority.
5. Optical spin uses the local texture correlation peak, interpolated separately within half a grid step in each direction. Original grid votes still determine confidence and agreement across windows. Marked-ball mode disables fallback estimates. Overlapping windows share frames, so agreement cannot guarantee a correct reading.
6. Club review can estimate face angle, face-to-path and dynamic loft given a supported club, regulation launch and usable pre-impact delivery model. The centered-contact assumption is explicit. Strike location stays unavailable. To construct two different impacts that produce the same ball and club velocities, run `cargo test --locked --manifest-path rust/lead/Cargo.toml --lib venue::strike_location`. Its optional replay compares five regression methods against center and historical-median controls by date. See [the input contract](../rust/lead/src/venue/strike_location.rs). The [club rotation study](CLUB-ROTATION.md) tests an extra cue from the head before and after impact.
7. The game uses the existing airborne profile. On landing, the surface, descent relative to the slope, remaining backspin and horizontal speed determine the first hop and subsequent roll. Flat, identical landings run farthest on green, then fairway, rough and sand. The presets are illustrative. Vegetation and deep-rough ground labels stop play at entry when a map supplies them. Mapped trunks can intercept airborne and rolling shots. The model drops the ball vertically at contact and keeps the underlying lie. It omits crown deflection and decorative shrubs. The shipped course has no separate deep-rough or bush polygons. Pin scoring still uses first landing. This change applies to the embedded phone games and browser demos. Standalone Unity modes use a separate simulator.

## Driver launch recovery

On mat and screen setups the app first tries the usual detectors. A missing result or a badly underestimated speed can qualify for recovery. The alternate track needs at least nine ordered centers after impact, gaps under 14 ms, at least 55 pixels of movement, median reprojection error below one pixel, 90–205 mph and impact 230 ± 25 ms before clip end. An existing fit must be slower than half the alternative, have more than one pixel of error and more than twice the alternative's error, and agree on impact time within 25 ms. Review preserves the original speed. The app discards rotation samples belonging to a replaced trajectory. The existing spin requirements still apply.

### Synthetic system check

This is a conditional test of the recovery rule on [launch benchmark v1](LAUNCH-BENCHMARK.md). Earlier aggregate results exist for this panel. With the existing temporal baseline predictions frozen, the Swift checker ran on 25 calibrated 960 × 540 frames at 240 fps. We used all regulation clips and whiffs as potential drivers, since club selection is absent. Foam predictions passed through unchanged. Cached launch triples lack the original residual and impact time. Two frozen runs allowed only missing results, then also allowed slow results assuming matching times and a 2.49 px error. Both produced identical predictions. No model was trained. Placement, live capture, club readings and spin are outside this test.

| Panel | Pass | No read | Inaccurate | Paired gains / losses | 90th percentile absolute error, mph / elevation ° / direction ° | Worst absolute error, same units |
| --- | ---: | ---: | ---: | ---: | --- | --- |
| Core | 1,142 / 1,200 | 5 | 53 | 1 / 0 | 1.65 / 0.37 / 0.14 | 31.66 / 3.10 / 1.32 |
| Stress | 258 / 300 | 0 | 42 | 0 / 0 | 2.10 / 1.09 / 0.56 | 95.28 / 12.69 / 11.37 |
| Foam | 298 / 300 | 1 | 1 | 0 / 0 | 0.45 / 0.28 / 0.08 | 3.27 / 1.42 / 0.36 |
| Whiffs | 200 / 200 | 200 expected | 0 false launches | 0 / 0 | — | — |

The core change was +0.08 percentage points with a paired 95% interval of 0 to +0.25 points. The other intervals were 0 to 0. The gain is inconclusive. On development one missing core result became an inaccurate read, so higher coverage can cost accuracy. Median and p95 time for the additional Swift analysis were 19.4 and 32.7 ms on an M4 desktop, excluding decoding and the baseline. The full input pipeline ran in 92 seconds with a reported maximum resident set of 189 MiB. Phone latency and thermal performance remain unmeasured.

## Synthetic launch comparison

The same neural and contrast predictions were reused across policies. Select on development, freeze submissions, then score all panels with the separate evaluator. Earlier aggregate results from this test set were already known. This is a system comparison with no new training. See [aggregate scores and submission hashes](../examples/benchmark/fusion.json) and the [benchmark protocol](LAUNCH-BENCHMARK.md).

| Policy | Core passes / 1,200 | No read | Inaccurate | Stress / 300 | Foam / 300 | False launches / 200 |
|---|---:|---:|---:|---:|---:|---:|
| Neural | 1,141 | 6 | 53 | 258 | 298 | 0 |
| Any regulation recovery | 1,143 | 2 | 55 | 258 | 298 | 0 |
| Gated recovery | 1,143 | 4 | 53 | 258 | 298 | 0 |
| Gated recovery plus blend | 1,144 | 4 | 52 | 258 | 298 | 0 |

The gate requires nine observations and a median absolute coordinate residual below 0.6 pixels. Its two additional correct readings give a paired 95% interval of 0 to 0.42 percentage points versus the neural baseline. The exploratory blend uses 25% contrast within the benchmark tolerances. It increases all three core mean absolute errors. Neither policy has demonstrated sufficient benefit for automatic scoring.

After generating the predictions in [burst replay](BURST-REPLAY.md), run

```sh
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- contrast-benchmark private/dev dev private/gated.json \
  --baseline private/dev-round/baseline.json --reuse private/contrast.json --policy gated
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- benchmark-score dev examples/benchmark/dev-answers.json private/gated.json \
  --baseline private/dev-round/baseline.json
```

## Optical experiment

The offline ranker supports `SpinNet.predict(..., refine=True)`. Keep the frozen model and inputs identical, compare both settings, and group by format and material. These are single-window synthetic results. The app additionally requires multiple consistent windows at high frame rate. Private weights and recordings are excluded.

| Held-out regulation subset | Score cutoff | Returned / attempted | Grid RPM / axis MAE | Interpolated RPM / axis MAE |
|---|---:|---:|---:|---:|
| All formats | 0.70 | 86 / 435 | 125.29 / 1.81° | 118.72 / 1.63° |
| 1080p at 240 fps | 0.70 | 51 / 198 | 33.22 / 1.55° | 26.21 / 1.37° |
| 1080p at 240 fps | 0.95 | 20 / 198 | 39.32 / 1.07° | 35.11 / 0.77° |

Every accepted regulation burst at 0.70 used dots. Only 13 of the 20 in the last row individually met both targets. The same high-confidence format on development returned 21 of 192, averaging 22.86 RPM and 1.98°. A high score alone cannot prevent aliasing at lower frame rates. The narrow test result cannot establish sub-degree accuracy for a future session.

## Verification

Run `bash ci/run.sh`, then the native suite with the [matching iOS assets](../iOS/README.md). The tests exercise pixel sweeps, fractional screen endpoints, stationary outlines, overlapping video exports, contrast polarity changes, optical abstention and interpolation, face inversion, roll ordering and trunk intersections. Rebuild the two phone game pages after changing course code with `cd course && npm ci && npm run build && npm run range`.
