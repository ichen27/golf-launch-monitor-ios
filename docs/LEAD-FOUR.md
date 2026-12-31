# Lead horizontal from images to launch

> **Historical 0.5× study.** Use [Lead Main](LEAD-MAIN.md) for new captures, generation and fitting. Reproduce this study at [the archived revision](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/176896f90815bb9222203a8adfaeb4d6b4e931ce).

This is an offline Rust experiment. The live camera and approved weights are unchanged. Use the [delivery generator](LEAD-DELIVERIES.md) for source conventions. Keep the replay windows, camera calibration, generated pixels, fitted weights and per-shot scores private.

## What the four models actually learn

1. The **ball tracker** scores moving image regions using a class-balanced logistic classifier, regresses a center correction and links detections over time. The diameter uses a stationary-ball calibration when available. No logo or texture rotation is decoded.
2. The **clubhead tracker** fits separate weights to incoming motion. It learns the displacement from a foreground component to the projected face landmark. Neither a face outline nor six degrees of rigid pose are observed. Both trackers use 27 features, dim and blur augmentation at the feature level, robust offset losses and full-batch gradient descent. The image proposals and dynamic programming are fixed algorithms.
3. The **contact model** learns a correction to the extrapolated separation time, club speed, attack and path. It estimates face, loft and two strike coordinates from the joint tracks. A club estimate requires a plausible approach and speed ratio. A ball-only result can retain geometric timing. Time is compared with a marked video departure, not independently measured first contact. No negative swings were available in this set.
4. The **launch model** estimates residual speed, elevation and direction around a calibrated 3D solve. It also predicts a statistical spin prior when the club passes the consistency check. The two regressions run in parallel on common measurements. Neither gets the true delivery, club identity or the other's training labels at inference. They use standardized robust ridge fits with four iteratively reweighted solves. The 3D solve uses timestamped rays, a ball-size constraint, gravity, row timing, and an arc prior on club motion. Clipped corrections and feasibility checks limit extrapolation. This cannot guarantee that every output obeys an exact contact law.

## Training and separation

The earlier all-history fit includes the field date. The historical mode reconstructs the frozen response and flight states through December 15 from pinned inputs, overlays fresh poses and ball motion on the pilot assets and excludes both transfer dates. All variants of one delivery and motion stay in a single vision split. The physics fit does include the vision development date. The development score measures synthetic vision performance, not independent validation of the physics model.

The historical run selected 274 scenarios before diagnostics. The generator keeps diagnostic scenes for inspection. The visual proxy, ground, wrist and motion screens prevent 90 scenarios from entering this automatic training path. That can underrepresent difficult strikes. Both drivers use the same visual mesh. The only iron is a seven-iron. The renderer is instantaneous Storm at 960 × 540, not an iPhone sensor simulation.

The training sample selects 16 clips per head across strike locations and 4 per head for development. The two driver samples are staggered. The contact and launch models also see six noisy rolling-shutter projections of each eligible training scenario. Vary position noise, clock origin, missing detections, scale and clip boundaries. Six perturbations are still one scenario. The validation objective sums absolute errors scaled by 3 mph, 1.5° and 1.5°, capped at five per quantity. A miss costs 15. Compare ridge penalties 0.1, 0.5 and 2 with correction multipliers 1, 0.5 and 0.25. Also report the uncorrected geometry. This is a small development search.

## Reproduction with private inputs

Use locked Cargo dependencies, OpenUSD with Storm, FFmpeg and ffprobe. The ordinary Rust tests and Clippy need no private inputs. The historical fit, generation and replay require the pinned studies and exact original directory structure. Use a new output directory. Run from `rust/lead` and set `RUNS` to the private study root containing `response-01`, `dec29-04` and `lead-scenes-01`. Supply the evidence file, camera package and replay folder through the variables below.

```sh
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
cargo build --locked --release --bin lead --example report
b=target/release/lead
mkdir "$RUN"
"$b" early "$RUNS" "$RUN/fit"
"$b" generate "$SHOTS" "$RUNS/dec29-04/folds.json" "$RUN/fit" "$RUNS/lead-scenes-01" "$PACKAGE" "$RUN/scenes"
"$b" capture "$RUN/scenes" "$RUN/captures" 16
"$b" train "$RUN" "$RUN/freeze"
"$b" replay "$RUN/freeze" "$FIELD" "$RUN/predictions.json"
"$b" score "$FIELD/Lead-05-recorded.csv" "$SHOTS" "$RUN/fit/fit.json" "$RUN/predictions.json" "$RUN/freeze/report.json"
target/release/examples/report "$RUN/freeze"
```

The optional `pack` command is restricted to the historical `lead-four-01/captures` directory. It replaces each complete NPZ with a lossless temporal delta only after verifying both pixel equality and the reconstructed NPZ digest. The loader accepts either format. Training records the capture manifest hashes. Freeze the binary, code and weight hashes before replay. The scorer alone joins the real predictions to the reference table and delivery fields by measurement ID. Inference uses the fixed movie manifest, original timestamps, calibration and trigger metadata.

The primary comparison reuses the previous triggers and locks. The automatic trigger scans known swing windows with a supplied resting position. The marked comparison supplies filmed departure and rest to both methods. All use archived camera and mat alignment calibration. FFmpeg resizing may differ from the old native decoder, and original clock gaps are retained. No mode tests background false alarms or end-to-end live capture. The 80 previously examined swings form one retrospective session. Keep the earlier model and evaluate on a genuinely new date before considering deployment.

## Retrospective result

The original trigger supplied 34 events. The earlier tracker accepted 19 launches. The Rust models returned estimates on all 34. The quality gates differ. Mean absolute errors on the 19 common reads got worse across all three ball metrics.

| Same swings | Earlier | Rust | Pairs |
| --- | ---: | ---: | ---: |
| Ball speed | 5.96 mph | 11.92 mph | 19 |
| Elevation | 2.20° | 3.44° | 19 |
| Horizontal direction | 3.80° | 4.81° | 19 |
| Club speed | 7.72 mph | 3.87 mph | 4 |

The image trigger with supplied resting position found all 80 recorded departures to within about one 240 Hz frame. All 80 speeds were high. Mean absolute errors were 15.25 mph, 2.65° elevation and 3.73° direction. Neither system passed all three tolerances on any swing. Supplying the known departure yielded 15.24 mph speed error. The uncorrected geometric estimate yielded 15.28 mph with the image trigger. Neither trigger timing nor the learned residual accounts for the bulk of this discrepancy. Five flagged references remain in the primary count. The remaining 75 still had 15.55 mph mean absolute error.

Of 47 image-triggered club estimates, 27 had a club speed reference among the 53 available. Club speed error was 4.35 mph on those 27. Toe and height errors were 17.38 and 6.13 mm on 43 pairs. The spin prior missed by 2,213 rpm and 24.57° of axis on 47 pairs. The still-air carry comparison used the predicted spin and launch with the historical flight solver, yielding 26.97 yd radial error on 46 pairs. These are monitor comparisons. No exact physical impact timestamp, surveyed strike marks or observed 2D landing locations were available.

This is a negative result for replacing the ball estimator. Test independent camera scale, target alignment, lens distortion and rolling-shutter timing on the actual device. Include idle, waggle and miss controls. Keep the 80-window score frozen and use a different date for the next comparison.

A separate diagnostic replays the exact automatic tracks with one camera or observation change at a time. It requires exact agreement with the saved uncorrected geometry before reporting any comparison. Store the score as `$RUN/report.json` for this optional check.

```sh
cargo run --release --locked --example sensitivity -- "$FIELD" "$RUN" "$RUN/Sensitivity.json"
```

Holding pixel tracks fixed, disabling the assumed +3 ms row readout gave 11.67 mph geometry error. Reversing its sign gave 8.49 mph. Separately, reducing the inferred range by 5% gave 9.74 mph. None passed the joint threshold for any swing. These post-test sensitivities do not determine the real sensor direction or physical distance. No change was applied to the scored model.
