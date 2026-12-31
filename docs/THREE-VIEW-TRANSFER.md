# Does a more realistic practice mat help find the ball?

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

A small offline study of Behind, Trail and Lead. The question is whether adding synthetic examples improves ball localization on saved iPhone frames. The answer for this experiment is **no consistent improvement**. Leave the app, production weights and trigger alone.

## Results on recordings

All three detectors used the same proposals, features, tree budget, seeds and threshold. Each cell gives correct locations at a preselected frame. The point must land within three working pixels of the marked ball, equivalent to six native pixels on the two high-speed views. A missing return or the wrong ball fails.

| Recorded view | Phone only | Phone + original | Phone + revised |
| --- | ---: | ---: | ---: |
| Behind, all saved clips | 29/32 | 32/32 | 30/32 |
| Behind, visible strikes only | 17/18 | 18/18 | 17/18 |
| Trail, all saved clips | 0/61 | 0/61 | 0/61 |
| Trail, visible strikes only | 0/44 | 0/44 | 0/44 |
| Lead at the intended mount | no footage | no footage | no footage |
| Overhead proxy, one source | 0/2 | 0/2 | 0/2 |

The strike rows are subsets. Behind had 3, 0 and 2 no-reads, with no wrong returns. The extra correct Behind mark for the revised arm came on a clip without a strike. The original and revised arms gained 3 and 1 correct frames over the phone baseline, losing none. Descriptive two-sided paired exact probabilities were 0.25 and 1.0. Behind individual fits scored 29/29/29, 32/30/31 and 30/30/32 out of 32. One visit per main view makes independent-session intervals unavailable. Do not interpret correlated clips as independent evidence.

Trail had 48, 44 and 45 no-reads and 13, 17 and 16 wrong locations. The same 44 confirmed strikes scored zero for all arms on the second frame as well. Every individual seed missed all Trail targets at both checkpoints on these strikes. On the two overhead excerpts every arm abstained. A separate four-frame low-speed phone diagnostic produced 1, 0 and 0 hits on two visible balls and no false locks on two empty frames. All 93 main reference frames had a ball, so they cannot measure empty-scene false locks.

| Event outcome | Phone only | Phone + original | Phone + revised |
| --- | ---: | ---: | ---: |
| Behind on time | 17/18 | 18/18 | 17/18 |
| Behind false alarms | 12/14 | 14/14 | 13/14 |
| Trail on time | 0/44 | 0/44 | 0/44 |
| Trail false alarms | 1/17 | 3/17 | 3/17 |

A fixed loss-of-brightness rule missed 1, 0 and 1 Behind strikes. Trail returned 0, 3 and 2 early times and no time on 44, 41 and 42 strikes. There were no late times. The overhead proxy had no time for either excerpt. An occluder or a hand removing the ball can mimic a shot. Some controls end in occlusion. Counts refer to visible evidence within saved clips only. There is no continuously observed duration or independent attempt log here. Do not extrapolate to alarms per hour or app capture rates.

## Why the simulated scores mislead

The untouched synthetic development set has 80 separate families, each seen from all three views. The three detectors scored **56, 64, 64** on Behind, **80, 80, 80** on Trail and **80, 80, 80** on Lead, each out of 80. Behind here is an existing 464 × 192 tap-centered crop with a search over the lower half. The real Behind input is upright 540 × 960 with a search over the lower half and no tap. Trail and Lead inputs use the full 960 × 540 raster. Keep every case including partial occlusions.

An after-scoring diagnostic found a candidate within tolerance in 32/32 real Behind frames, just 15/61 real Trail frames and 0/2 overhead frames. For Trail there was a candidate within six working pixels in every frame, but the revised ranker never chose a correct one even before applying its confidence cutoff. Simply lowering the cutoff cannot fix the result. Addresses can show other balls, a club against the target, shadows and projected graphics. These are hypotheses for a new training set. The two overhead crops have a different scale and uncertain timing. They do not validate Lead.

## What changed in the images

Run `lead matched-finish MATCHED OUTPUT` on an existing matched-range export. The original exposure integration and poses stay fixed. Pixel rays intersect the ground so the generated pile, seams and wear follow the camera projection. A color and brightness mask protects foreground objects approximately. Optical blur, signal-dependent noise, tone and MP4 encoding are fitted together. The procedure does not measure the phone's lens or recover its complete image processing.

Using the four 30 Hz development pairs, fit frames 4–18 and inspect 19–33 of those same shots after encoding. In an annulus of radii 18–36 pixels around the ball, the mean absolute mismatch across scenes in median high-frequency luma magnitude fell from 2.73 to 0.12 levels. The mean mismatch in consecutive-frame luma change fell from 0.191 to 0.049 levels. The largest shift of a **window-level** ball center was 0.302 pixels. These metrics describe image appearance on the calibration clips. They cannot establish tracking accuracy. The 240 Hz exports reuse the 30 Hz fit as an assumption. No reference pixels are pasted into synthetic frames.

## Protocol and reproduction

Follow the [measurement standard](MEASUREMENT-STANDARD.md) and [split checks](MEASUREMENT-SPLITS.md). Use Rust and FFmpeg on a private copy of the data. The offline `lead::venue::indoor::study::transfer_archived` API accepts the study folder, fresh model folder, inventory and optional alternate-frame folder. The Rust trainer writes JSON trees. Archived scoring reads only digests of the historical serialized model files. The published fitted results refer to the [original study](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/cec19469e8f970729d14cfdd648ba89f1b41f364).

1. Create a private study directory. Before fitting, record the plan in `RUN.md`. Use `inventory.jsonl` for all source assets with day, session, event or render family and SHA-256. Include every calibration clip and group variants. Record a separate mapping from frame ID to source hashes and extraction settings. The checker can detect split conflicts in the inventory and byte-identical training and evaluation arrays. Those checks alone cannot prove the mapping. In this run 637 inventoried assets passed, and a separate extraction reproduced all 968 main arrays byte for byte.
2. Under `study/`, provide upright uint8 RGB `STEM.npy` arrays and JSON lists `train.json` and `blind.json`. Every row has `stem`, `view` (behind, trail, lead), `domain`, `mode` and `group`. Only training has `center`, an [x, y] array in the supplied raster, or null for a known empty frame. Training sources are phone/real, paired/raw, paired/finished, omni/raw and omni/finished. Match the two rendered variants on prefix, source, view, group and center using underscore + mode as the suffix. Blind domains are replay, extra and sim.
3. Put the movie roster in the root `blind.json`. Use only sequence, date, view and path. Extract frame 380 Behind and 60 Trail in presentation order, no auto-rotation, resize by area to 960 × 540 and rotate Behind clockwise. The high-angle proxy is an unsigned 960 × 540 gray stream with frame 0 repeated across RGB channels. Movie stems use the view and zero-padded sequence, e.g. `trail-003`. In `departure/` put the second Trail frames at index 200 with the same stems and a matching blind `sensitivity-roster.json`.
4. Keep the answer key separate until the prediction lock is written. For scoring, key the reference dictionary by stem with panel, center, status and bracket. Use the panel names behind, trail, lead_proxy, extra, sim_behind, sim_trail and sim_lead. Convert native pixel centers with `lead::venue::indoor::score::upright`. Status is strike, no_departure, ambiguous, unavailable or static. The strike bracket is the inclusive pair [last stationary frame, first departing frame]. Use `address_unknown` to exclude unresolvable locations. A null center otherwise means absent.

```bash
cargo test --locked --release --manifest-path rust/lead/Cargo.toml --lib venue::indoor:: video_club::matched::finish::
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- transfer-departure "$ROOT/blind.json" "$ROOT/models" "$ROOT/departure/timed.json" --freeze-study "$ROOT"
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- transfer-score "$ROOT" "$KEY" "$ROOT/results.json"
```

Only use a fresh output directory. Verify the source and frame mapping on a clean extraction. Never load untrusted fitted model files. The scorer checks the lock and keeps missed returns in the denominator. The second Trail check reuses the fixed locations on confirmed strikes. Each clip supplies at most one departure time, scored within two frames either side of the optical bracket. This is offline disappearance detection, with lookahead of up to 45 frames. It does not estimate physical contact, speed, spin or launch direction.

### Design choices and limits

Four older phone videos supplied 23 Behind windows with 14 balls and nine negatives. The mixed arms added 96 training families × three cameras and five frames from each of three matched Omniverse cameras of **one** motion. The undated overcast source stayed out of fitting. The paired archive applies the finish to decoded JPEG images. The matched-camera pass also re-encodes MP4. The two mixtures compare the whole change. Relative to the real-only arm they also introduce two previously absent angles. No production or pretrained weights enter the study.

The fixed detector searches up to 72 bright candidates with radial color, contrast and symmetry features. Candidates within three pixels train as positives, those at least 14 pixels away as negatives, with 25% positive mass per source. The mixtures use 50% phone, 40% paired and 10% matched examples by weight. Extra Trees uses 96 trees, depth 12 and minimum leaf size two, from seeds 41, 73 and 137. Use the winning location from the seed with the median winning confidence, accepting at 0.50. Do not select the best seed.

The predeclared screen required at least five percentage points gained in both phone views, no extra false locks and no decline in timed hits. Neither mixture cleared it. The dates were separated for this fit. These historical recordings were already known from development. Identity and site separation are unconfirmed. A new evaluation needs independent sessions and the real Lead mount. Model other balls, a club touching the silhouette and human occlusions, then require evidence of an outgoing ball before calling a strike.
