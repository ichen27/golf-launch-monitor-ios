# Club, shot and scene coverage

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

Use the [measurement standard](MEASUREMENT-STANDARD.md) and [check all source inventories](MEASUREMENT-SPLITS.md) before training or comparing models.

The `bag-v3` schedule uses the [new foam impact and flight equations](FOAM-PHYSICS.md). See the [current assignments and example pairs](../examples/coverage/bag-v3). Generate fresh caches before training. The following published results and rendered-file counts belong to `bag-v2`. [Inspect the coverage report](../examples/coverage/coverage.json), [the training scenes](../examples/coverage/field-train.csv) and [the evaluation scenes](../examples/coverage/field-test.csv). See the [model inventory](../vision/models/README.md) for deployment status. A training run leaves the installed iPhone models untouched.

## Offline results

The [camera evaluation](../examples/coverage/evaluation.json) includes every attempt, with breakdowns by club, shot, scene and tempo. The two-stage detector trained for 15 dense and 16 precision epochs. Each launch must be within 3 mph and 1.5° on **both** launch angles. The 1,000-clip holdout produced the following results.

| Holdout | Passed | No read |
| --- | ---: | ---: |
| Regulation | 459 / 468 | 0 |
| Foam with a fixed 7 g setup | 402 / 466 | 3 |
| No-contact controls | 66 / 66 stayed quiet | 0 false launches |

The foam subset from 6 g up to 8 g had 91 passes in 92 attempts. Below 6 g the count was 93 of 139. These are post-scoring groups. The camera solver received the same configured mass for every foam shot. Ball construction, speed and swing distribution may also differ across the groups.

The [matched transfer evaluation](../examples/coverage/transfer.json) replays **43,500 identical noisy observations** for both generations. Every club has 100 examples per shot type. Each system uses its standard network first and tries the extended network only for inputs outside the standard training bounds. Both use the same illustrative flight coefficients and no optical spin. Mean absolute carry error covers returned predictions. The within-10-yard count includes every attempt in its denominator.

| Synthetic carry | Earlier exports | New candidates |
| --- | ---: | ---: |
| Returned | 39,381 / 43,500 | 40,765 / 43,500 |
| Within 10 yd | 21,398 / 43,500 | 24,693 / 43,500 |
| Mean absolute error | 12.11 yd | 11.08 yd |
| 7-iron within 10 yd | 798 / 1,500 | 855 / 1,500 |
| Soft high EVA 7-iron within 10 yd | 51 / 71 | 50 / 71 |
| Soft high EVA 7-iron mean absolute error | 7.37 yd | 7.51 yd |

The trial supports better aggregate coverage under the new simulation. The small soft 7-iron slice shows no improvement. The new candidates share the test simulator's assumptions. Real-world transfer and any advantage over previously deployed weights remain unverified.

### Replaying the historical delivery audit

The [short-game delivery audit](../examples/club-lab/delivery-audit.json) used seed 72104, separate from the transfer table above (seed 75101). Use [the Rust audit](../rust/vision/src/delivery/audit.rs) with each system's own Swift solver. Both reports count 5,250 fairway wood shots off the ground and 5,250 off a tee. Pitching wedges are a separate group.

Across both systems the largest change in carry error was 0.000095 yd. One candidate 6-wood error moved from 9.99999992 to 10.00000485 yd. The Rust replay counted 20,069 of 43,500 within 10 yd compared with 20,070 originally. The earlier system stayed at 21,050. The scoring cutoff remains 10 yd. Preserve the published scores for historical comparisons.

## Example frames

These are unmodified frame 8 JPEGs, numbered from zero, from the field evaluation clips. The model sees an impact window, with a simplified golfer and procedural scenery.

| Cluttered room, 1.75 m net | Course, no net |
| --- | --- |
| ![Room and spare balls](../examples/coverage/room-6600062.jpg) | ![Clear fairway](../examples/coverage/course-6600008.jpg) |
| **Simulator, 4 m net** | **Range, no net** |
| ![Simulator screen and net](../examples/coverage/simulator-6600572.jpg) | ![Range with basket](../examples/coverage/range-6600541.jpg) |

## Coverage contract

Each complete block includes every club crossed with every shot. Each camera block repeats the grid with both regulation and practice balls. Both numerical outcomes come from the same incoming delivery. The [sampler](../rust/lead/src/spin_evidence/simulation/curriculum/generate.rs) changes speed, dynamic loft, face, path, angle of attack, impact position, contact response and downswing time. It samples the delivery before computing launch. No target carry is supplied.

| Clubs | Nominal lofts in degrees, in order |
| --- | --- |
| Driver | 10.5 |
| 3W, 4W, 5W, 6W, 7W, 8W, 9W | 15, 16.5, 18, 19.5, 21, 22.5, 24 |
| 2H, 3H, 4H, 5H, 6H, 7H, 8H, 9H | 17.5, 20, 22.5, 25.5, 29, 33, 37, 41 |
| 4i, 5i, 6i, 7i, 8i, 9i | 22, 25, 28.5, 32.5, 37, 41.5 |
| PW and six degree-marked wedges | 46, 48, 50, 52, 54, 56, 60 |

Iron values use midpoints of [Club Up Golf's published ranges](https://www.clubupgolf.com/wp-content/uploads/2024/02/Golf-Club-Loft-Chart.pdf). Wood and hybrid values are representative assumptions informed by [Mitchell Golf](https://www.mitchellgolf.com/golf-club-loft-chart/) and equipment specifications. Gaps such as 6W and 8W use interpolation. The 8H and 9H continue the upper hybrid progression. These values are adjustable simulation defaults. There is no population-weighted average in the equipment references. The original shot-matrix study also retains specialties such as putts.

- **15 deliveries** include full, half, three-quarter, high, stinger, draw, fade, slice, hook, thin, chunk, shank, chip, open face and soft high. A shank uses a rounded hosel contact and a right-handed deflection. Thin strikes use a lower leading-edge normal. Chunks lose speed before impact. The soft-high iron stratum adds loft and includes light EVA balls to cover an ambiguous part of the transfer problem.
- **Tempo and arc** vary across three downswing bands from 0.18 to 0.38 s. Length, radius, delivery angle and acceleration affect the visible arc. Backswing fraction scales speed. The videos cover the impact window. They do not simulate a full-body backswing or measure wrist motion.
- **Camera scenes** include rooms, simulators, courses and ranges. Each venue has examples with no net and nets at 1.75, 2.5 and 4 m. Capture stops at the net or indoor back wall. The renderer varies mat, fairway, rough, sand and carpet, clear and cluttered scenes, day, warm, cool, dim, bright and shaded lighting, and white, yellow, orange, pink, red and lime balls.
- **Balance** applies to each club and ball type for shot, tempo and individual scene factors. All venue and net combinations occur across the split. Other factors rotate independently. The checks do not require every possible combination of color, light, surface and shot. Unusual combinations are stress cases. Their frequency does not estimate real play.

## Checked datasets

| Pipeline | Training | Independent checks |
| --- | ---: | --- |
| Foam transfer | 36,000 pairs | 4,000 pairs, also replayed with changed rebound |
| Extended transfer | 72,000 pairs | 4,000 wider-range pairs, also replayed with changed rebound |
| Temporal club delivery | 32,768 tracks per head | 4,096 development and 8,192 test |
| Ball-only and club-assisted fusion | 49,152 pairs per model | 8,192 shared test |
| Optical ranker and club camera study | 870 swings in this run | 870 development and 870 test |
| Regulation spin prior | 1,740 synthetic regulation launches plus earlier reference dates | 870 synthetic launches plus the last reference date when exporting |
| BallNet field adaptation | 928 clips in this run | 928 full-frame sequences |
| DenseBall and PrecisionNet | 6,240 cropped and 2,400 full-frame clips | 960 development and 1,000 held out |

The [shared checks](../rust/lead/src/spin_evidence/simulation/curriculum.rs) require at least 435 paired deliveries, 870 motion swings or 928 detector clips. The extra 58 clips are no-contact controls. The audit checks spin-axis signs, hosel and edge contact, turf loss, open face, swing diversity and scene coverage. Camera seed ranges are disjoint. New caches identify their version and source seeds. Calibration and color training use a full-frame panel alongside the original auxiliary data. The scaling study uses 12,064 training, 1,856 development and two 928-clip evaluation splits. The temporal study validates its training prefixes and validation tail. The launch correction study uses at least 928 unique swings per split regardless of view count.

The counts describe **source attempts**. A short track, invisible ball or ambiguous rotation can prevent a supervised feature from being extracted. Keep these attempts in evaluation denominators. Never substitute an invented detection. The numeric models receive their normal features. Lighting and clutter affect simulated measurement error. Venue and color belong to camera rendering and grouping. They are excluded from model inputs. A historical launch record without video cannot establish camera or club coverage.

The [training sample](../examples/coverage/foam-train.csv) and [evaluation sample](../examples/coverage/foam-eval.csv) contain the first complete 435-pair blocks from the standard model. Speeds are mph, angles are degrees, spin is rpm, mass is g and diameter is mm. Multiply speed by loss to get delivered head speed. Material codes 0–3 represent sponge, EVA, polyurethane and compressed foam scenarios. The observation columns include measurement noise. Practice and regulation columns are simulated labels. The scene CSVs contain assignments only. The verified file counts in the report come from checking the rendered clips, extracted crops and motion windows. Bulk renders, private backgrounds, reference exports and weights stay outside Git.

## Reproduce

The [Rust coverage module](../rust/lead/src/spin_evidence/simulation/coverage.rs) keeps the published bag-v3 table in `report_original_bag` with its original 32,768 delivery examples. `report_archived` checks the later short-game distribution and 65,536 training examples. Both functions take a fresh directory. Compare the published numerical labels and camera rosters using the regression test.

```sh
cargo test --release --locked --manifest-path rust/lead/Cargo.toml --lib -- --include-ignored simulation::coverage:: simulation::curriculum::
```

The archived [video generator](../rust/lead/src/spin_evidence/simulation/images/field.rs), [trajectory generator](../rust/vision/src/trajectory/dataset.rs) and [motion generator](../rust/lead/src/spin_evidence/simulation/images/motion.rs) preserve the earlier study. Prepare 928 clips per field split, the crop, training, patch and extended development and holdout trajectory schedules, and 870 motion events per split. Keep room for about 15 GB of outputs plus 25 GiB of working space. On the saved dataset, check the metadata, seed order and per-clip crop counts.

```sh
D=private/bag-v3
cargo run --release --locked --manifest-path rust/lead/Cargo.toml -- coverage-report "$D/audit" --field "$D/video" --trajectory "$D/trajectory" --motion "$D/motion"
```

For the common transfer panel, append `--compare-transfer old/FoamModel.json old/FoamExtended.json new/FoamModel.json new/FoamExtended.json` to the coverage command with your own exports. The script groups the files by curriculum version and records individual and fallback results. Use [the two-stage training commands](TRAJECTORY.md) and score each split using the final checkpoints. The checked-in evaluation contains aggregate statistics only.

Use [the released BallNet checkpoint](BALLNET.md) for `private/shots.pt`. For the original detector and color baselines use a separate full-frame root with the full-frame option as shown in [the vision guide](VISION.md). Use [the model commands](../vision/models/README.md) for the delivery and fusion studies. Motion evaluation normally rotates camera settings across strikes. Add `--matched` to repeat each evaluation strike under every camera setting. This takes substantially more space.

## Limits and comparison policy

The equipment references inform the head and shaft geometry, effective masses and ball scenarios. A 203 g driver head is distinct from the mass of the entire club. Foam examples include a 3.5 g, 42 mm EVA scenario and a 9 g, 43 mm urethane scenario. The 7 g, 42.6 mm EVA profile remains an assumption. Rebound, compliance, friction, turf losses, drag, foam spin and sensor noise need physical calibration. Foam impact and short-window drag are approximations. A hosel-like strike on a wood is a stress case.

The `soft_iron_EVA` counts describe 6–8 g EVA observations at 50–65 mph and 28–36° launch. They test representation only. A speed match cannot identify a unique original swing. Balanced stress cases may reduce performance on common shots. Evaluate both coverage and error on a frozen, representative mix and on stress groups separately.

Preserve the [locked launch benchmark](LAUNCH-BENCHMARK.md) for historical comparisons. Older archives and published scores describe earlier generators. Use the corresponding release revision to replay them. For the new detector panels the foam fit uses a fixed 7 g setup across the mass sweep. Report that setup error separately from a known-mass experiment. New synthetic scores cannot establish real carry accuracy. Validate using independent measured swings and paired reference readings before promoting weights.
