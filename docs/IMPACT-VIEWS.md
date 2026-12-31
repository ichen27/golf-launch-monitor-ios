# Where should the phone go for an unmarked ball?

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

Keep an 18° rear view as the control for physical tests. A wider view helped ball speed and elevation in this indoor simulation, but the current club tracker often lost the head before it could estimate delivery. No tested position produced an optical spin reading. The [current spin fallback](../iOS/Core/Spin.swift#L61-L88) takes ball speed, elevation and direction. It cannot use a clearer view of the face directly.

[Watch four synchronized views](../examples/impact-views/comparison.mp4) · [Inspect a full-resolution example](../examples/impact-views/sample/0001-range) · [See the ball-only placement study](PLACEMENT.md)

The 40× slow motion shows a driver and 7-iron. The header gives simulated incoming club speed. A caption after impact gives the independent estimate or shows a missing reading. The synchronized crops show the same swing and shutter phase at each position.

## Matched indoor sweep

Angles start directly behind the ball and increase toward the side opposite the golfer. Radius is horizontal distance from the ball. Height is lens height above the mat. At 18° and 1.86 m, the lens is 1.77 m back and 57 cm across. At 12° it is 1.82 m back and 39 cm across. Measure these distances separately from camera aim.

Every view returned ball launch on 48/48 strikes. A pass requires errors at most 3 mph in speed and 1.5° in both launch angles. Club counts include only returned deliveries. A return can still be wrong. The last column requires both a launch pass and any club return.

| Angle | Radius | Height | Ball passes / 48 | Ball speed MAE | Club returns / 48 | Bright / 24 | Dim / 24 | Both / 48 |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 12° | 1.86 m | 89 cm | 46 | 1.35 mph | 24 | 22 | 2 | 24 |
| 18° | 1.86 m | 89 cm | 47 | 1.22 mph | 21 | 19 | 2 | 21 |
| 25° | 1.86 m | 89 cm | 48 | 0.98 mph | 14 | 13 | 1 | 14 |
| 25° | 1.86 m | 110 cm | 47 | 0.89 mph | 12 | 11 | 1 | 12 |
| 45° | 1.86 m | 89 cm | 48 | 0.53 mph | 3 | 3 | 0 | 3 |
| 18° | 2.50 m | 90 cm | 46 | 1.45 mph | 18 | 16 | 2 | 17 |
| 25° | 2.50 m | 90 cm | 48 | 1.09 mph | 17 | 15 | 2 | 17 |
| 45° | 2.50 m | 90 cm | 47 | 0.70 mph | 13 | 12 | 1 | 13 |

All nine joint losses going from 18° to the raised 25° position were club failures. In all 36 club misses at that raised position, [ClubTrack](../iOS/App/Experimental/ClubTrack.swift#L101-L105) failed to construct a pre-impact path. The learned delivery estimator never received those tracks. Its accuracy on supplied coordinates misses this failure mode.

Backing up can improve estimates on a smaller subset. On the 12 strikes where both the 18° control and distant 45° view returned a club reading, club speed mean absolute error fell from 6.98 to 2.72 mph and path error from 4.86° to 2.67°. But the distant 45° view returned only 2 of 24 irons. The 12° view added four joint successes and lost one versus the control. All three net gains came from irons.

## Repeat and exposure check

On 48 fresh strikes the 12° view again added three club returns, 22 versus 19. It gained five joint successes and lost two. Each view passed 45 launches. The difference in club coverage again came entirely from bright scenes. There were no false launches on the four whiffs in either set at any tested view.

| Matched comparison | Sweep 18° | Sweep 12° | Repeat 18° | Repeat 12° |
|---|---:|---:|---:|---:|
| Ball speed error, 48 each (mph) | 1.22 | 1.35 | 1.24 | 1.47 |
| Club speed error, 20 then 17 common returns (mph) | 6.43 | 5.05 | 4.35 | 3.80 |
| Club path error on those same returns | 4.11° | 3.00° | 4.11° | 3.86° |
| Spin rate error, 40 common returns per set (rpm) | 1,276 | 1,271 | 1,278 | 1,280 |
| Spin axis error on those same returns | 12.97° | 12.95° | 9.69° | 9.78° |

The apparent repeat spin advantage if each view uses its own 41 readings disappears when comparing the 40 shared readings. Differences this small provide little reason to move the phone for spin.

The shutter control repeated each 18° scene with the exposure interval reversed. Bright originally used 0.25–1 ms and dim used 2–3.8 ms. Short versus long exposures yielded 27 versus 14 club returns in the sweep and 20 versus 15 in the repeat. Across the 96 pairs, 23 returned a club only at short exposure and five only at long exposure. Shortening exposure improved dim returns from 2 to 8 in the first set and 4 to 5 in the repeat. The renderer holds brightness and noise fixed and samples the shutter four or seven times, respectively. A real phone may raise gain or produce a darker image. Test added light and log actual exposure before prescribing a shutter setting.

For a physical test, compare 18° with 12° in good light at the same height and radius. Use simultaneous cameras and swap mounts, or randomize short blocks with one phone. Check driver and iron separately. Record every attempt, verify contact locations independently and repeat on another day. Keep the control if club gains disappear or launch performance degrades beyond the chosen tolerance.

## Strike and spin

The [projected edge tracker](CLUB-ROTATION.md) returned no complete rotation fits in the sweep. A second approach uses the whole moving silhouette. After subtracting the temporal median, [contact_motion](../rust/lead/src/spin_evidence/contrast/motion.rs) suppresses the resting ball and samples motion around a projected swing arc. It extrapolates horizontal and vertical residuals to the inferred impact time separately on each side. Each fit needs at least two observations 2–16.5 ms from contact, spanning at least 3 ms and reaching within 8 ms.

The direct lateral estimate is the negative mean horizontal residual divided by the cosine of the camera angle. It assumes a centered head silhouette, a right-handed setup and small local changes in perspective. It abstains for missing fits or cosine below 0.4. A moving shadow, shaft or departing ball can shift the centroid. The vertical residual mixes head height, depth, timing and club geometry. There is no direct high/low estimate here.

In the sweep the control yielded 29/48 usable lateral estimates, 13 within 5 mm. Mean absolute error on those 29 was 7.35 mm versus 10.44 mm for always guessing center. At close 45° the cue was worse than center, 12.27 versus 10.61 mm on 27. Other strikes remain unread. The three-zone score groups offsets inside ±5 mm together.

The control returned estimated spin on 40/48, with errors averaging 1,276 rpm and 12.97°. Across all eight positions, no strike met both strict targets of less than 100 rpm and less than 1° absolute wrapped axis error. Signed axes use the same convention in the solver and labels. These errors depend on the simulated distribution of impacts and the fitted model's training distribution.

### Can a rigid head fit recover height?

The [3D pose model](CLUB-POSE.md) fits the head, hosel and shaft to motion gradients. It receives club family, estimated impact time, camera launch and estimated speed. It can attempt a fit even when the main club tracker fails, using a launch-based speed prior. This comparison uses the difference fit for both coordinates. Each center control uses only accepted rows.

| Position | Pose reads / 48 | Lateral error vs center | Height error vs center | Both within 5 mm / 48 |
|---|---:|---:|---:|---:|
| 18° control | 19 | 5.19 vs 10.32 mm | 5.21 vs 4.20 mm | 5 |
| 12° | 21 | 4.46 vs 10.58 mm | 5.26 vs 3.96 mm | 8 |
| Raised 25° | 18 | 5.34 vs 9.35 mm | 4.66 vs 4.40 mm | 5 |
| Close 45° | 15 | 9.92 vs 10.35 mm | 3.92 vs 3.95 mm | 1 |
| 18° repeat | 16 | 2.43 vs 8.14 mm | 6.09 vs 4.13 mm | 6 |
| 12° repeat | 19 | 2.49 vs 8.33 mm | 6.41 vs 3.89 mm | 9 |

The repeat is particularly revealing. At 12°, driver height averaged 3.78 mm error against 4.92 mm for center on 11 accepted strikes. Iron height averaged 10.04 mm against 2.48 mm for center on eight. All 19 accepted shots were bright. Check club-specific face origin and head geometry before treating a height estimate as useful. Compare the same clubs under controlled lighting on a fresh day.

### Does the silhouette help infer spin?

The optional correction fits a separate ridge regression on four motion residuals for each club and view, using the [existing correction routine](../rust/lead/src/spin_evidence/replay.rs). Four contiguous folds per club hold out whole swings. Baselines are center contact and the native spin estimate. Missing cues or insufficient training rows retain the baseline, and missing spin stays missing. At 18°, only 14 spins were adjusted. Average errors over 40 changed to 1,263 rpm and 12.74°. This exploratory fit cannot establish a useful spin improvement.

## How to reproduce

With stable Rust, rescore the saved synthetic data from the repository root. This needs no footage, model files or Apple hardware.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib portrait::views::
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- view-score examples/impact-views/rows.json
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- view-score examples/impact-views/repeat-rows.json --repeat
```

[Rows](../examples/impact-views/rows.json) and [repeat rows](../examples/impact-views/repeat-rows.json) store one synthetic answer per swing and separate predictions per condition. The [summary](../examples/impact-views/summary.json) and [repeat summary](../examples/impact-views/repeat-summary.json) give counts, error columns, common-read comparisons, corrections and whiffs. Angles are degrees, time is seconds and contact is in millimeters. Empty fields indicate no reading. The four whiffs in each set have no physical launch or spin. Ignore their unused sampled shot parameters.

To regenerate movies, use macOS, Rust, OpenGL and FFmpeg with libx264. Native inference requires a Mac with Xcode and the private model files. Put BallNet.bin, DenseBall.bin, PrecisionNet.bin and SpinModels.json in private/native/Fixtures and Delivery.bin in private/native/Experimental. Their SHA-256 prefixes in that order were 0166f6aeec5f, aa4fdddef8f3, 6834321ac1a1, 82421ab0a18e and 371ddf3a22be. Start with unused output directories.

The [Rust rendering library](../rust/lead/src/portrait/views/render.rs) retains the archived panel generator. Use `panel(root, 0..52, &VIEWS)` and `panel(repeat, 52..104, &REPEAT)` with distinct directories. Build the frozen native tool with `bash iOS/Tools/build-impact-views.sh`. For each panel use [replay_views](../rust/lead/src/spin_evidence/contrast/motion.rs) on the clips directory, then `synthetic` on each clip folder and its predicted row. Save those two sets under `predictions/ID.json` and `features/ID.json`. Never pass the answers folder to the estimator.

```sh
cargo run --release --locked --manifest-path rust/lead/Cargo.toml -- view-score private/grid --save-rows private/grid/rows.json
cargo run --release --locked --manifest-path rust/lead/Cargo.toml -- view-score private/repeat --repeat --save-rows private/repeat/rows.json
cargo run --release --locked --manifest-path rust/lead/Cargo.toml -- view-demo private/grid/clips private/grid/rows.json private/demo.mp4
```

The four-view demo uses the same 28 moving frames and six held frames per swing at 6 fps. Label typography depends on the platform font. The data and video comparisons are historical controls.

For one phone clip, use `cargo run --release --locked --manifest-path rust/lead/Cargo.toml -- contact-motion phone private/shot.mov private/club.json` with the [calibrated replay inputs](CLUB-ROTATION.md#replay-one-phone-recording). Use original timestamps and camera-derived estimates. Never provide reference strike or delivery labels as crop hints.

## What the simulation controls

- Each set contains 24 driver strikes, 24 iron strikes and four misses. The first five placements came first, then 12°, the two additional distant views and a shutter control on the same swings. The repeat uses fresh seeds. This is a placement experiment with frozen networks, separate from the [launch model benchmark](LAUNCH-BENCHMARK.md).
- The [generator](../rust/lead/src/portrait/views.rs) uses the free-head impulse solver with assumed world-axis inertia and an 8 ms damping time for post-impact angular velocity. Contact ranges span ±18 mm laterally and −10 to +10 mm vertically for driver or −6 to +5 mm for 7-iron. Head shapes, lighting, dimple shading and shaft response are approximations.
- The 42.67 mm white ball has no ink. A 1920 × 1080 camera samples at 240 fps with rolling readout, blur, noise and H.264 compression. Aim is 0.72 times the sine of the angle in meters downrange and 37 cm high. The comparison includes framing. Each clip has 35 pre-impact frames, 23 more frames and 30 copies of the final frame for the native replay window.
- [Native replay](../iOS/Tools/ImpactViews.swift) sees a movie, selected club and ideal calibration including ball center, target, tee and height. It must estimate impact time. Answers stay separate until scoring. This bypasses live capture, alignment error and missed triggers. Synthetic coverage cannot predict on-device reliability.
