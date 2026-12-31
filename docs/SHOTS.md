# SwingScope shot library

See [training coverage](TRAINING-COVERAGE.md) for current split requirements. Published results and archives use their original generators.

Download and open the [interactive report](../examples/shots/trials.html) in a browser. It works offline. Pick a club, shot and training clip to inspect the simulated delivery and flight. Switch the results table between clubs and shot types. The [trial data](../examples/shots/trials.json) contains the training inputs, positive crop counts and paired test outcomes. The [half-speed 6 iron](../iOS/Fixtures/HalfIron/Replay.mov) and [pitching-wedge chip](../iOS/Fixtures/Chip/Replay.mov) use separate demonstration seeds. In the Mac app choose **Range → Outdoor iron**, select either example and press **Play example swing**.

## What was trained

BallNet learns whether an image crop contains a ball and estimates its center and diameter. The club and impact labels drive the renderer. The detector does not predict the shot name, strike location, club path, angle of attack or eventual carry. The flight integrator, spin models and foam conversion weights are unchanged.

The [sampling code](../rust/lead/src/portrait/matrix.rs) defines 890 combinations of 33 club profiles and 44 scenarios. Some shots only make sense with particular clubs. These are synthetic design choices, with no manufacturer or player calibration.

- Driver, 2/3/4/5/7/9 woods, 2–7 hybrids, 2–9 irons, wedges every 2° from 44° to 64° and a putter. PW, GW, SW and LW stand for 46°, 50°, 56° and 60° in this experiment.
- Full swings, 25%, 50%, 75% and shorter grips. Wedges also have 10%, 35%, 60% and 90% swings. A 50% swing halves the sampled full club speed. Choking down reduces effective shaft length by 25–85 mm and samples 62–91% speed. Neither prescribes distance.
- Chips, pitches, bump and runs, flops, bunker escapes, flyers, punches, stingers, recoveries, shots off the deck, low and long drives, tap-ins, lag putts and whiffs.
- Draws, fades, hooks, slices, pull-hooks, push-slices, pushes and pulls. Right-handed conventions apply. Positive angles point right. Path ranges roughly from −18° to +18° and attack from −14° to +9°.
- Heel, toe, high and low face, thin, top, chunk, heavy, shank, sky and pop-up. Impact offsets move the club relative to the ball. The collision approximation uses speed, dynamic loft, face, path, attack, effective mass and losses. Explicit templates set some launch and spin values on unusual strikes. Turf, sand and hosel interactions are approximations. Club meshes are shared by family.

Training used 4,342 additional rendered 240 fps clips, split evenly indoors and outdoors. There were 3,433 regulation and 909 foam clips, six ball colors, six lighting conditions, four mat treatments, exposure variation, camera heights from 16 to 105 cm and viewing angles from 0° to 64°. The 4, 9 and 13 g foam examples use simplified early flight. There are at least four training clips per pairing, with extra short-game and rare cases. Coverage does not span every combination of lighting, equipment and delivery.

Starting from the [color detector](COLOR.md), seven epochs used 239,909 crops including 96,032 positives. All 890 pairings supplied positive examples. Of the 4,342 clips, 4,327 supplied at least one positive crop. Fourteen tap-ins and one bump and run supplied none. Training uses labeled flight patches in addition to image proposals. Evaluation uses only proposals from pixels and camera calibration for the track and launch fit.

## Results on unseen seeds

The same 979 rendered clips were scored before and after training. A track needs at least five visible moving centers within three pixels at 960 × 540. The regulation launch score requires speed within 3 mph and both elevation and direction within 1.5°. Every strike counts, including no-reads. These pre-cut Python tests exclude the live trigger and do not measure hardware accuracy.

| Measure | Color detector | Shot detector |
| --- | ---: | ---: |
| Tracked strikes | 849 / 946 | 867 / 946 |
| Tracked foam strikes | 214 / 227 | 218 / 227 |
| Tracked regulation strikes | 635 / 719 | 649 / 719 |
| Regulation fits returned | 624 / 719 | 639 / 719 |
| Regulation launches within tolerance | 530 / 719 | 544 / 719 |
| Practice swings with a false linked track | 0 / 33 | 0 / 33 |

Half-speed shots scored 32/32 tracks and 27/27 regulation launches within tolerance. Chips scored 19/19 and 8/13, flops 11/12 and 4/7, shanks 16/19 and 0/14, and the 400-yard group 8/12 and 0/12. Ordinary long drives scored 11/12 and 10/12. Individual groups are small. On the earlier [color confirmation set](COLOR.md), foam tracking went from 267/288 to 273/288, all 126 white-ball launches remained within tolerance and all 14 original controls produced no read. This repeat check is separate from the new holdout.

**Failure modes.** Of 719 regulation strikes, 91 were outside the launch solver's 15–205 mph, 0.1–60° elevation or ±30° direction limits. The bounded Python fit still returned 60 estimates on those 91. Overall, 95 of the 639 returned estimates missed tolerance. Tiny chips, putts, very high shots, large sideways misses and extreme speeds need particular scrutiny. A plausible number can be wrong. The Swift implementation differs from the Python benchmark. Test against paired real high-speed video and independent launch data before trusting distances.

The 48 training examples named 400-yard use 225.5–226.5 mph ball speed, about 17° launch, 2,300–2,400 rpm and a 15 mph tailwind. The [game integrator](../course/physics.js) gives 399.6–402.2 yards of carry and 418.6–421.0 yards total on a flat fairway with those inputs. This is a stress test beyond the current speed limit. The report plots the synthetic input launch, including assumed spin. Foam examples omit regulation projections.

## Reproduce

The [BallNet release](BALLNET.md) and [original controls](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/176896f90815bb9222203a8adfaeb4d6b4e931ce/docs/SHOTS.md) preserve the reported 4,342 training clips and 979 test clips. The following Rust library calls rebuild the later study with the additional 928-clip coverage panel in each split. Keep those runs separate when comparing totals.

1. Use the [Rust vision environment](../rust/vision/README.md), a Mac with CGL and a fresh study folder. Call [`lead::spin_evidence::simulation::images::library::shots`](../rust/lead/src/spin_evidence/simulation/images/library.rs) twice with the study’s `data` folder, the split `train` or `test`, and two workers.
2. Use [`dimple_vision::ball::training::Schedule::Shots`](../rust/vision/src/ball/training.rs) with `collect(data, crops, 2, true)` where `crops` points to `data/crops`. Call `reproduce_archived(crops, prior, output, device, 7)` with the [color checkpoint](COLOR.md#reproduce) as the prior and a fresh `shots.pt` output.
3. Run [`dimple_vision::ball::score::Study::matrix`](../rust/vision/src/ball/score.rs) on `data/test` once per detector. Save the results to `prior.json` and `final.json` in the study folder. Use `Study::color` for the separate confirmation regression. For replay fixtures, call [`images::practice::demos`](../rust/lead/src/spin_evidence/simulation/images/practice.rs) with the demo and fixture directories.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib -- portrait::matrix::
cargo run --release --locked --manifest-path rust/vision/Cargo.toml --bin camera-report -- \
  shots private/matrix private/matrix/trials.json
```

The report command writes JSON and sibling HTML. Each training row includes a seed, club, scenario, club speed in mph, face coordinates in mm and a launch array of ball speed in mph, elevation and direction in degrees, spin in rpm and axis in degrees. Whiffs have a null launch. Test rows contain paired results with the prior detector under `before`. The [iOS instructions](../iOS/README.md#enable-inference) cover export. Weights and large datasets are distributed through the GitHub release. The local render cache stays outside Git.
