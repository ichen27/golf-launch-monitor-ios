# Trail ball selection in a reconstructed room

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

This is an offline development experiment with recorded iPhone clips. It does not change the live detector. A joint success requires the right starting ball within three pixels at 960 × 540, at least three linked outgoing observations and a departure in the window from two frames before last rest to two frames after first motion.

For new visual comparisons use the [shared golfer and seven-iron](SHARED-GOLFER.md). The measurements below use the earlier study assets.

## First locked comparison

| Trail recordings | Clips | Strikes | Previous | Revised | Revised + room |
|---|---:|---:|---:|---:|---:|
| Original simulator | 61 | 44 | 14 | 43 | 43 |
| Additional simulator | 74 | 7 | 1 | 7 | 7 |
| December 13 room calibration | 42 | 27 | 0 | 12 | 27 |
| Later December 13 room | 3 | 2 | 0 | 2 | 2 |
| December 14 home check | 36 | 23 | 1 | 12 | 8 |

The 35 gains on 51 simulator strikes came from the revised detector. Changing its training mix made no further difference there. The new room examples recovered 15 more strikes in the matched calibration set. On the December 14 home recordings the same change **lost four** and gained none. Light footwear often outranked the orange ball.

| Location at setup | Previous | Revised | Revised + room |
|---|---:|---:|---:|
| Original simulator | 23/61 | 61/61 | 61/61 |
| Additional simulator | 29/73 | 71/73 | 72/73 |
| December 13, both groups | 1/45 | 21/45 | 44/45 |
| December 14 home | 14/29 | 18/29 | 14/29 |
| Wrong selection on empty setups | 2/6 | 6/6 | 6/6 |

All three versions had zero false departures on 113 saved controls (84 simulator and 29 home). There were two unknown setup locations, excluded only from address scoring. The study cannot estimate false alarms per hour or the chance of missing an unrecorded swing. The simulator was one visit. Of the original 44 simulator strikes, ten informed the pilot. On the other 34 the result changed from 6 to 33. The additional 74 files were annotated separately from the predictions. All seven additional strikes were among the 23 with shifted framing. They share a session with the original simulator recordings.

The first comparison used frame indices 60, 116 and 172, then replayed from 60. One supplemental clip departed at frame 129. Excluding it leaves 49/50 joint simulator successes for each revised arm. Nominal frame rate was 240 Hz, with occasional timestamp gaps. These are frame tolerances, not measured millisecond errors.

## Follow-up after seeing the errors

Both follow-ups sample 60, 88 and 116 and only check motion from 116. The earliest reference departure was 129. All three runs produced byte-identical fitted weights. These changes were chosen after inspecting misses. They require fresh recordings before deployment.

The stricter cover rule improved the room-trained model from 8/23 to 17/23 on the second home day and reduced false selections on empty frames to 2/6. It also cut simulator successes from 50/51 to 34/51, so it is unsuitable as a general replacement. The combined rule keeps partial white targets eligible, adds evidence for a saturated orange upper rim, and checks for at least four compact orange discs consistent with a slow trajectory when consecutive ball images overlap.

| Combined development replay | Previous | Base weights | Room weights |
|---|---:|---:|---:|
| Original simulator strikes | 14/44 | 43/44 | 43/44 |
| Additional simulator strikes | 1/7 | 5/7 | 5/7 |
| December 13 home strikes | 0/29 | 29/29 | 29/29 |
| December 14 home strikes | 1/23 | 22/23 | 22/23 |
| False departures | 0/113 | 0/113 | 0/113 |
| False targets on empty setups | 2/6 | 6/6 | 6/6 |

The final rule recovered most of the lost white-ball detections while improving slow orange launches. Both training mixtures scored the same strike counts. This supports testing the tracking changes on a fresh visit. It does **not** establish a benefit from adding the room examples to the final system. A candidate by itself is unreliable for a ready indicator. No app changes or real Lead accuracy claims follow from this run.

![Cropped synthetic orange, white and empty target areas on wood, rug and mat](trail-room/synthetic-crops.jpg)

The [aggregate result CSV](trail-room/results.csv) includes overlapping diagnostic subsets. Do not add its rows. Previous is the historical detector, base and room are the initial revised arms, cover denotes the strict check, and combined denotes the last development run.

## What changed

The [previous study](INDOOR-FLIGHT.md) used a single setup frame and a grayscale flight check. Both revised arms take the median probability across three 96-tree ExtraTrees models (seeds 41, 73, 137) before adjusting for white upper-rim evidence. Brightness cuts and red excess propose discs. Three setup frames vote for a stationary center, with a soft location and size preference. The acceptance thresholds on this ranking are specific to this study. They do not represent calibrated probabilities.

Both arms use the same RGB flight check. It requires sustained loss at the selected point and at least three moving observations consistent with a path out of that position. A separate color signal helps retain orange streaks. The reported time marks loss of the stationary ball. The scoring reference brackets last rest and first departure. Contact and the observed path coordinates lack independent 3D ground truth.

* **Revised** gives 50% of the fit weight to 23 real Behind setup frames and 50% to 288 previously rendered examples from 96 three-view families.
* **Revised + room** preserves those real frames and their weight, assigns 25% to the same prior renders and 25% to 256 new room frames. This comparison tests changing the synthetic mixture at a fixed tree budget. It does not isolate the effect of orange pigment, sample count or lighting individually.

The room uses eight Blender Cycles backgrounds estimated from December 13. Each has 32 deterministic variations in position, cover, lighting, focus, compression and partial occlusion. There are 190 orange targets, 28 white targets and 38 empty target areas. Of the 190 orange examples, 140 include an iron. Ball and iron training patches are composited. The separate camera study renders the dimpled ball in 3D. No home movie pixels or Trail labels enter the tree fit. December 13 informed scene and algorithm choices. The first simulator pilot also informed algorithm development. December 14 home was set aside for this revision but had already appeared in the previous report. All results are retrospective.

## Three camera positions

The daylight seven-iron stage retains its animation. The camera layer defines Behind, Trail and Lead in the same world. Each camera uses the same 61 swing times at 30 Hz and 25 impact times at 240 Hz. The layer and render product share optics. Projected centers are geometric labels, including when the club hides the ball. Group all three views and both rates as **one** swing in a split. The outdoor renders are separate from this training comparison.

Blender cameras share the station poses, with the indoor ball placed on top of the mat. Indoor geometry outside the recorded views is estimated. More camera angles provide synchronized supervision but cannot establish real performance for a new phone position.

## Reproduce the study

Use the private [indoor study](INDOOR-FLIGHT.md) assets and FFmpeg. To rescore a sealed replay, stage the inputs below in a new study directory and keep the key separate until scoring. The output `scores.json` must be absent.

```sh
cargo test --locked --release --manifest-path rust/lead/Cargo.toml --lib venue::indoor::
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- trail-room-score "$ROOT" "$ROOT/keys.json"
```

The [historical implementation](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/cec19469e8f970729d14cfdd648ba89f1b41f364) used Blender 5.2 and Cycles. Keep the original eight backgrounds for that baseline. The optional Rust `lead::venue::indoor::shared::review::room_archived` API uses a [shared room export](SHARED-GOLFER.md) and a local Kit service for fresh camera controls. Its lighting, surface shaders and rendered pixels can differ. The archived Rust APIs `indoor::bay::plates::generate_archived` and `indoor::trail::replay_archived` generate the room variations and refit both arms before blind replay.

The private study needs these additional inputs.

* `RUN.md` records the comparison and scoring plan. `base/inventory.jsonl` uses the measurement split schema. Include calibration movies as train in the inventory, mark evaluation movies as dev, and separate recording days and sessions. Only the explicit frame list is fitted. The verifier rejects any overlap between fit events and replay events.
* `base/train.json` lists upright RGB8 NumPy frames with event_id, arm (real or indoor), view, center (working pixels or null), path, sha256 and source (inventory asset digest). `base/movies.json` lists stem, panel, event_id, path and sha256 for native landscape 1920 × 1080, 240 Hz recordings. `base/frame-hashes.json` maps previously exported stems to the NumPy digest for frame 60. Rendering supplies the aug inventory and targets.
* Fit and replay produce `replay/lock.json`. The scorer also needs `old/old.json` keyed by the same stems with previous point and motion objects, plus `old/lock.json` mapping that filename to its SHA-256. These are the frozen detailed arm of the prior study, extended with the same pinned model and grayscale replay for added clips.
* Join only after sealing. `keys.json` maps every stem to center, address_unknown, status and bracket using the prior study convention. `scores.json` includes the per-movie results, denominators, joint gains and losses and hashes. Keep original media, keys, weights, room packages and player geometry private.

For the three archived outdoor cameras, use `lead::video_club::matched::stage::views(study, output)` and `matched::capture::matched` with `fixed_views` enabled and `STATIONS` in Trail, Lead, Behind order. These remain offline Rust APIs.

Use a separate fresh experiment root with the same inputs for each follow-up. Pass `--refine` for the strict check or `--combined` for the additive rule with slow tracking. Verify tree hashes against the first fit. The local pickles are internal fit records. Scoring requires only their hashes, with no deserialization.

The rendered pre-impact ball centers differed from camera projections by 0.82 px Behind, 0.70 px Trail and 0.18 px Lead. In a separate smoke check, the initial room model used swing indices 0, 7 and 14 at 30 Hz and then the 25-frame 240 Hz burst. It localized the Trail ball within 0.71 px and marked burst index 12, with six measured path positions. This single swing checks projection and timing alignment.
