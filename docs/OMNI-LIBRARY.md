# Recorded 7-iron swings and timing transfer

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

A single indoor swing supplies two camera views and a 21-joint inertial recording. The [library builder](../vision/omni_library.py) keeps each attempt intact. It writes full source-rate body tracks and a separate table of timing landmarks. The [comparison](../vision/omni_library_check.py) transfers two landmarks to the [existing body and club](OMNI-MOCAP.md). Individual body positions remain available in the private tracks. A timed avatar does not reproduce the source golfer's whole motion.

## Inputs and scope

Use the development selection from [Oh et al., MultiSenseGolf v4](https://doi.org/10.7910/DVN/LCCLLW). Its archive lists CC0 1.0. See the [study methods](https://doi.org/10.1038/s41597-026-08648-4) for joint order, inertial estimation and camera limitations. Keep recordings, participant-level results, motion arrays and stages private. A data license does not grant rights to unrelated avatars or recordings.

Each CSV row needs unique `shot`, matching `group_id` and `golfer`, `club` of `7-iron`, `license` of `CC0-1.0`, and `clock_or_track_flags`. Supply `imc`, `front_timestamps` and `fpv_timestamps` paths and hashes using the suffixes `_file` and `_sha256`. Paths are relative to the manifest. The builder verifies all three hashes. Supply `front_sha256` and `ball_sha256` for duplicate detection only. Each camera needs its own `front` or `fpv` prefix with `_impact_source` (zero-based frame) and `_impact_unix_s`. Include the [baseline track screening fields](OMNI-MOCAP.md) for stage generation.

## Reproduce the study

Install [vision dependencies](VISION.md), SciPy and h5py. For stage export add OpenUSD Python bindings and scikit-image. Set the two input variables per [motion setup](OMNI-MOCAP.md). Choose a new, private output directory. The first two commands that process recordings run entirely on local files.

```bash
work=$(mktemp -d)
python -m vision.omni_library "$IMC_MANIFEST" "$work"
node vision/omni_events.mjs > "$work/events.jsonl"
python -m vision.omni_library_check "$work/events.jsonl" "$ARC_LAB_ROOT" "$IMC_MANIFEST" "$work"
python -m unittest tests.test_omni_library tests.test_omni_mocap tests.test_omni_grasp
```

Choose a row marked `matched` in `timing.csv`. Repeat the check with `--stage "$SHOT"` for each chosen ID in one invocation. Open the resulting self-contained USDC files in a USD viewer, 0–720 at 240 time codes per second. Impact is tick 432. Each contains 199 authored poses. The procedural golfer wears the [smooth grip](OMNI-HANDS.md). This path requires no commercial scan. The [separate comparison workflow](OMNI-COMPARISON.md) accepts `--timing "$work/swings.csv" "$SHOT"` when authorized character assets and a device profile are available.

## What the data means

- Each `tracks/*.npz` contains untrimmed `joints_m` with shape T × 21 × 3, Y up, in the original sensor frame. The hip is joint 0 and can move. Subtract it for pelvis-relative motion. The right and left hand proxies are 16 and 20. Neither fingers nor clubhead are tracked.
- `time_s` uses the front impact annotation as zero. `front_s` and `fpv_s` use their respective camera labels. Preserve each clock and all flags. Camera frame numbers use each view's native clock. A source label can be visibly wrong. Never substitute a frame count divided by nominal fps for the recorded timestamps.
- For usable windows, `hand_y_m` is the midpoint of both hands relative to the pelvis, resampled over the last second at 240 Hz with 15 ms Gaussian smoothing. The 241 points add no temporal resolution to the source. `landmarks_s` contains rising half-height, apex and descending half-height relative to the first and last heights respectively. A moving start affects these values. The older raw maximum in `hand_peak_before_ms` can differ from this smoothed apex.
- `swings.csv` labels quick, medium and extended arcs by time from apex to the annotation, using 300 and 400 ms cutoffs. This is a timing convention. The window does not necessarily begin at address, and the hands and shaft can reverse at different times.
- The comparison uses rising half-height and apex only. It constrains the local clock rate to 0.4–2.0 and joins the original motion at unit speed 80 ms before impact. The original delivery, ball flight and finish are shared. The signed errors in `timing.csv` are simulated minus recorded seconds converted to milliseconds. Errors are recomputed from the retimed grip path. Use the descending crossing as the unfitted timing check.
- Keep each participant and all their derived scenes in one partition. The selection was screened by outcomes and used in development. None is a blind accuracy benchmark. Do not feed file names, IDs or reference labels to a vision model.

## Results on the development selection

| Step | Attempts | People |
| --- | ---: | ---: |
| Recorded with two views | 200 | 23 |
| Clean source clock and usable arc | 105 | 21 |
| Within the clock rate limits | 80 | 17 |

Of 95 review-only records, 92 carried clock or track flags. Three otherwise clean records lacked a usable arc. A further 25 clean arcs required excessive time adjustments. The 80 transfers comprised 18 quick, 52 medium and 10 extended arcs. At the descending half-height, mean absolute timing error fell from 32.6 to 28.1 ms. Median error fell from 29.6 to 25.5 ms. The change helped 62 of 80 swings. Both fitted landmarks are excluded from that comparison.

Independent visual inspection of one example per group supplied 23 approximate reversal intervals. Of the 22 arcs available for comparison, 20 peaks were in those intervals. The median distance to the interval midpoint estimate was one 30 fps frame. All 23 front views cropped out the strike. In three head views, visible departure disagreed with the annotated frame. Avoid using those timestamps as contact evidence. This inspection checks consistency with recorded motion. It cannot establish 3D club delivery, a grip style, sub-frame impact or iPhone performance.

For separate 21-joint animations fitted from individual camera clips, see [Video swing animations](VIDEO-SWINGS.md).
