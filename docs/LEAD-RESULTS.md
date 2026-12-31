# Lead at 0.5× and 240 fps

> **Historical 0.5× study.** Use [Lead Main](LEAD-MAIN.md) for new captures, generation and fitting. Reproduce this study at [the archived revision](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/176896f90815bb9222203a8adfaeb4d6b4e931ce).

This evaluation covers early launch in Dimple builds 122143 and 122144. Both use the same weights and geometry. Build 122144 keeps the session menu accessible after pausing the camera. **No real Ultra Wide shots were available.** The real recordings below come from the Main lens. Neither the simulation nor the replays establish the accuracy of a live 0.5× session.

**The largest gain came on tees.** In the calibrated simulation the new model passed 24 of 28 teed strikes, up from 18. On the mat it passed 9 of 13, down from 10. The additional reads improved coverage. The model was less precise on the shots both systems read. In a replay of real 1× shots it passed 8 of 32, compared with 9 for the previous system. Use the Ultra Wide build for field testing. Keep the Main detector for 1×.

The earlier Main comparator is **deprecated**. Use [verified exports](ENVIRONMENTS.md) for both cameras in any new comparison.

## Training coverage

Omniverse rendered 334 impact clips (12,358 frames) from one right-handed base swing. The exposure model approximates the iPhone’s 960 × 540 tracker input. Each 37-frame clip contains 50 ms before and 100 ms after contact. The [render protocol](LEAD-RTX.md) covers 13 clubs, six ball colors, five lighting levels and four venues. The videos have no tracers. Both evaluation arms use the same compressed images.

The training split contains 223 clips, including 200 strikes and 23 stationary controls. Development has 42 clips and the held-out test has 43. The 26 Home clips form a separate obstruction check with overlapping motion families. Split by motion variant, the test cannot measure transfer to a new golfer.

The model trained on 155 teed strikes at 16 heights above the surface, 45 strikes off the surface and 23 practice swings, including 15 with a teed ball. A 35 mm gap appears in the held-out test. The 40 mm gap appears in training and development only. Counts at each height describe coverage, not independent trials.

| Gap under ball | Training strikes | Training controls | Test strikes | Test controls |
|---:|---:|---:|---:|---:|
| 0 mm | 45 | 8 | 13 | 2 |
| 3 mm | 27 | 2 | 3 | 0 |
| 5 mm | 20 | 1 | 6 | 0 |
| 7 mm | 16 | 3 | 4 | 0 |
| 8 mm | 17 | 3 | 6 | 0 |
| 9 mm | 6 | 1 | 0 | 0 |
| 10 mm | 5 | 0 | 0 | 0 |
| 12 mm | 12 | 3 | 0 | 0 |
| 14 mm | 6 | 1 | 0 | 0 |
| 16 mm | 8 | 0 | 1 | 0 |
| 17 mm | 5 | 1 | 0 | 0 |
| 19 mm | 3 | 0 | 0 | 0 |
| 20 mm | 6 | 0 | 1 | 0 |
| 23 mm | 6 | 0 | 0 | 0 |
| 27 mm | 6 | 0 | 1 | 0 |
| 35 mm | 6 | 0 | 6 | 0 |
| 40 mm | 6 | 0 | 0 | 0 |

The selected [five-frame detector](LEAD-TEMPORAL.md) used 152,506 proposal examples. Its SHA-256 is `ab61f125fc07bb1521a657541f5fa0a98e342b6e619f0aed1a40d1e62cc83f80`. A separate 24-shot TrackMan export supplied launch-distribution weights for the weighted candidate. Each render’s own simulated delivery and flight provided its labels. No real video went to the GPU workers.

On the 39 development strikes, the previous model read 19 and passed 10. The unweighted temporal model read 28 and passed 16. The TrackMan-weighted temporal model read 31 and passed 21. None launched a ball on the three practice controls. We selected the weighted model before running the held-out and field comparisons.

Three initial preview failures had no image statistics. When a later worker reproduced the failure, eight successive image buffers were entirely black, including in a preview with an unteed ball. The same views rendered after warmup. That points to a renderer startup issue. It cannot establish the cause of every earlier failure. Only clips passing frame and label checks entered the dataset. Separate warnings about hand mesh normals may affect local shading.

## Held-out simulated launches

A read is a confident forward and upward 3D launch within Play’s speed limits. A pass requires absolute errors at most 3 mph for speed and 1.5° for both launch angle and direction on the same shot. Both rates include missed strikes in their denominators. The three error columns report mean absolute error on reads only. False launches use stationary controls. All results are offline.

| Method or subset | Read | Pass | Speed mph | Launch ° | Direction ° | False launches |
|---|---:|---:|---:|---:|---:|---:|
| Previous detector | 30/41 (73%) | 28/41 (68%) | 1.23 | 0.19 | 0.30 | 0/2 |
| Temporal detector | 37/41 (90%) | 33/41 (80%) | 1.33 | 0.21 | 0.51 | 0/2 |
| Previous · floor | 11/13 (85%) | 10/13 (77%) | 1.28 | 0.13 | 0.19 | 0/2 |
| Previous · teed | 19/28 (68%) | 18/28 (64%) | 1.20 | 0.22 | 0.36 | — |
| Temporal · floor | 11/13 (85%) | 9/13 (69%) | 1.68 | 0.20 | 0.67 | 0/2 |
| Temporal · teed | 26/28 (93%) | 24/28 (86%) | 1.19 | 0.22 | 0.43 | — |
| Temporal · ≤0.5 ms | 27/29 (93%) | 26/29 (90%) | 1.24 | 0.21 | 0.50 | 0/2 |
| Temporal · >0.5 ms | 10/12 (83%) | 7/12 (58%) | 1.58 | 0.22 | 0.52 | — |
| Temporal · bright | 7/8 (88%) | 7/8 (88%) | 1.29 | 0.19 | 0.31 | — |
| Temporal · dark | 7/7 (100%) | 7/7 (100%) | 1.20 | 0.17 | 0.42 | 0/1 |
| Temporal · day | 8/10 (80%) | 7/10 (70%) | 1.28 | 0.22 | 0.56 | 0/1 |
| Temporal · dim | 6/7 (86%) | 4/7 (57%) | 1.89 | 0.36 | 0.65 | — |
| Temporal · twilight | 9/9 (100%) | 8/9 (89%) | 1.14 | 0.16 | 0.58 | — |
| Temporal · Bay | 13/15 (87%) | 11/15 (73%) | 1.48 | 0.17 | 0.50 | 0/1 |
| Temporal · Fairway | 14/15 (93%) | 13/15 (87%) | 0.92 | 0.17 | 0.55 | — |
| Temporal · Range | 10/11 (91%) | 9/11 (82%) | 1.73 | 0.33 | 0.45 | 0/1 |
| Temporal · blue | 4/5 (80%) | 3/5 (60%) | 1.50 | 0.31 | 0.49 | 0/1 |
| Temporal · lime | 1/1 (100%) | 1/1 (100%) | 1.81 | 0.02 | 0.26 | — |
| Temporal · orange | 4/5 (80%) | 4/5 (80%) | 0.71 | 0.09 | 0.26 | — |
| Temporal · pink | 3/4 (75%) | 3/4 (75%) | 1.04 | 0.24 | 0.28 | — |
| Temporal · white | 22/22 (100%) | 19/22 (86%) | 1.54 | 0.23 | 0.62 | — |
| Temporal · yellow | 3/4 (75%) | 3/4 (75%) | 0.52 | 0.14 | 0.36 | 0/1 |
| Temporal · 3W | 3/3 (100%) | 2/3 (67%) | 1.92 | 0.11 | 0.29 | — |
| Temporal · 4i | 2/2 (100%) | 2/2 (100%) | 0.63 | 0.18 | 0.36 | 0/1 |
| Temporal · 5W | 3/3 (100%) | 3/3 (100%) | 0.52 | 0.16 | 0.29 | — |
| Temporal · 5i | 5/5 (100%) | 4/5 (80%) | 1.44 | 0.14 | 0.34 | — |
| Temporal · 6i | 2/3 (67%) | 2/3 (67%) | 1.49 | 0.38 | 0.49 | — |
| Temporal · 7i | 2/3 (67%) | 2/3 (67%) | 0.75 | 0.20 | 0.44 | — |
| Temporal · 8i | 4/4 (100%) | 3/4 (75%) | 1.98 | 0.33 | 0.84 | — |
| Temporal · 9i | 1/1 (100%) | 1/1 (100%) | 1.19 | 0.04 | 1.37 | 0/1 |
| Temporal · Driver | 7/8 (88%) | 7/8 (88%) | 1.18 | 0.20 | 0.50 | — |
| Temporal · GW | 4/4 (100%) | 4/4 (100%) | 1.16 | 0.20 | 0.47 | — |
| Temporal · LW | 1/1 (100%) | 1/1 (100%) | 0.44 | 0.40 | 0.83 | — |
| Temporal · PW | 2/3 (67%) | 1/3 (33%) | 3.20 | 0.34 | 0.61 | — |
| Temporal · SW | 1/1 (100%) | 1/1 (100%) | 0.19 | 0.25 | 0.45 | — |

This comparison supplies the address, tee gap, camera pose, aim and impact window. It uses the nominal 3 ms sensor readout. It skips automatic setup, the live trigger, the last address recheck and spin. Long synthetic exposures can produce separated images of one ball. Repeated variants share a motion source.

Among the 29 strikes read by both models, joint passes fell from 27 to 26. Mean absolute errors changed from 1.25 to 1.41 mph in speed, 0.18° to 0.22° in elevation and 0.30° to 0.54° in direction. The net gain came from covering additional shots.

### Trigger sensitivity

| Method or subset | Read | Pass | Speed mph | Launch ° | Direction ° | False launches |
|---|---:|---:|---:|---:|---:|---:|
| Trigger · default | 24/41 (59%) | 22/41 (54%) | 1.21 | 0.24 | 0.48 | 0/2 |
| Trigger · centered | 36/41 (88%) | 32/41 (78%) | 1.44 | 0.24 | 0.49 | 0/2 |

- Default search triggered on 26/41 strikes, missed 15 and fired on 0/2 practice swings. 0 were early and 1 late by more than one frame.
- Centered search triggered on 39/41 strikes, missed 2 and fired on 0/2 practice swings. 0 were early and 1 late by more than one frame.

The [trigger replay](LEAD-TRIGGER-REPLAY.md) re-centers the model on the detected event. It extends the short source windows with repeated endpoints, supplies the render pose to geometry and uses 45° tilt with zero roll at the trigger. Centered search approximates tapping the correct ball. This still cannot measure live setup or scoring success.

Live automatic setup centers the search region on the measured ball and uses a perspective footprint. The replay uses a fixed square extending 84 pixels each way. The default run leaves that square at its starting position. The centered run starts it at the exact projected address. The two runs do not predict live acquisition rates.

Only 11 of the 41 strikes meet both the live roll limit of ±1.5° and the nominal exposure cap of 0.5 ms. On that small subset the earlier model passed 7, the new model passed 9 and the new model with the centered trigger passed 8. This is an exploratory slice selected after scoring. The other clips test sensitivity to camera conditions beyond those limits.

### Additional checks

| Method or subset | Read | Pass | Speed mph | Launch ° | Direction ° | False launches |
|---|---:|---:|---:|---:|---:|---:|
| Exact render timing · base | 30/41 (73%) | 30/41 (73%) | 0.56 | 0.18 | 0.33 | 0/2 |
| Exact render timing · temporal | 38/41 (93%) | 37/41 (90%) | 0.80 | 0.25 | 0.55 | 0/2 |
| Home obstruction · base | 12/24 (50%) | 11/24 (46%) | 1.09 | 0.25 | 0.44 | 0/2 |
| Home obstruction · temporal | 12/24 (50%) | 11/24 (46%) | 0.86 | 0.22 | 0.60 | 0/2 |

Exact timing substitutes the renderer’s known readout for the app prior. Home includes motion variants used for training elsewhere. Neither check was used for selection.

## Real Main lens transfer

The 32 Lead attempts use previously reviewed addresses and event markers plus the same per-event mat and drop geometry. The original arm reuses archived fits. Both arms use the same solver source, with separate builds. The archive assumes 0 ms sensor readout. A second temporal replay assumes 3 ms. Both use independent TrackMan references from December 20. These are detector comparisons on already located events. They exclude live trigger, setup, spin and carry.

| Method or subset | Read | Pass | Speed mph | Launch ° | Direction ° | False launches |
|---|---:|---:|---:|---:|---:|---:|
| Original · all | 19/32 (59%) | 9/32 (28%) | 1.81 | 0.77 | 1.85 | — |
| Temporal · all | 20/32 (62%) | 8/32 (25%) | 1.93 | 0.76 | 2.35 | — |
| Original · both read | 16/16 (100%) | 8/16 (50%) | 1.65 | 0.68 | 1.94 | — |
| Temporal · both read | 16/16 (100%) | 7/16 (44%) | 1.60 | 0.77 | 2.15 | — |
| Original · at least 75 mph | 2/9 (22%) | 0/9 (0%) | 4.83 | 0.34 | 0.99 | — |
| Temporal · at least 75 mph | 4/9 (44%) | 0/9 (0%) | 3.66 | 0.73 | 3.04 | — |
| Temporal · 3 ms | 20/32 (62%) | 10/32 (31%) | 1.49 | 0.80 | 2.10 | — |

With matched timing, the temporal model made one extra read overall but lost one pass. Direction error increased even on the 16 shared reads. Neither system passed any of the nine strikes at or above 75 mph. Using 3 ms in the temporal arm yielded two passes on those nine. This is a sensitivity check. An actual Ultra Wide recording is needed to validate timing. All real Lead examples project the target to the right, so the leftward reflection has only software test coverage.

## Ball and club observation quality

- Departing ball within 2 pixels of its simulated reference on 373/566 linked points. The reference has 560 eligible projections, including occlusions. Median linked error was 1.42 px.
- Approaching club within 5 pixels of its simulated reference on 226/390 linked points. The reference has 356 eligible projections, including occlusions. Median linked error was 3.46 px.

Club observations track a projected sweet spot. A research-only circular swing prior estimates speed. Dimple does not use this estimate for scoring. Face angle, club path, spin and carry have no validated improvement in this experiment.

- Synthetic club speed was available on 33/41 with a reference, 41 total, 1.85 mph MAE and 31 within 5 mph.
- Main lens club speed was available on 13/28 with a reference, 32 total, 6.91 mph MAE and 9 within 5 mph.

## Launch benchmark v1

The [v1 system comparison](LAUNCH-BENCHMARK.md) deliberately runs the Lead detector outside its usual framing. The app keeps other positions and Main on their respective paths. Strike cells show passes and no-reads. Control cells show false launches.

| Split | System | Core | Stress | Foam | Whiffs |
|---|---|---|---|---|---|
| dev | Previous | 98/240 · 133 no-reads | 13/60 · 46 no-reads | 5/60 · 37 no-reads | 0/40 |
| dev | Temporal | 67/240 · 171 no-reads | 13/60 · 46 no-reads | 3/60 · 41 no-reads | 0/40 |
| test | Previous | 473/1200 · 688 no-reads | 59/300 · 237 no-reads | 29/300 · 177 no-reads | 0/200 |
| test | Temporal | 363/1200 · 832 no-reads | 57/300 · 242 no-reads | 28/300 · 205 no-reads | 0/200 |

Paired gains and losses count the change in successful attempts against the previous detector. A success on a control means the system correctly withheld a launch. Differences and 95% intervals are in percentage points.

| Split | Panel | Gains | Losses | Difference | Paired 95% interval |
|---|---|---:|---:|---:|---:|
| dev | core | 10 | 41 | -12.9 | -17.9 to -7.9 |
| dev | stress | 2 | 2 | +0.0 | -5.0 to +5.0 |
| dev | foam | 1 | 3 | -3.3 | -10.0 to +1.7 |
| dev | control | 0 | 0 | +0.0 | +0.0 to +0.0 |
| test | core | 66 | 176 | -9.2 | -11.6 to -6.8 |
| test | stress | 15 | 17 | -0.7 | -4.3 to +3.0 |
| test | foam | 13 | 14 | -0.3 | -3.7 to +3.0 |
| test | control | 0 | 0 | +0.0 | +0.0 to +0.0 |

The specialized model lost 110 passes and added 144 no-reads on the 1,200 core test strikes. Both models withheld a launch on all 200 whiffs. These results support keeping the model confined to regulation Lead Ultra Wide. The small tee study alone would not justify using it for the other cameras.

Use the [first session plan](FIELD-LIVE-3D.md#first-session-with-the-ultra-wide-camera) for the missing phone comparison. Record every attempt. Keep reference values out of model inputs and evaluate a separate session after any adjustment.
