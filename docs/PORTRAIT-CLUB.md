# Locating the clubhead in upright video

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

Dimple uses a small, optional Core ML model to find the visible center of the clubhead on each of five frames approaching contact. Look in **Clips → Measurement details** for **Clubhead model**, **Motion trace** (the existing fallback), or a declined trace. The five positions also appear in the swing replay. Earlier takeaway and later follow-through still use the motion tracker. The white moving edge and projected face remain separate estimates.

This detector is for portrait regulation video. The earlier [ClubNet study](MOTION.md) used a different camera. The foam delivery network, marked-ball rotation, and regulation delivery estimates have separate inputs. In particular, the new tracker cannot establish contact, shaft pose, impact location, face angle or true 3D speed from these points. A review may show both a good track and delivery inferred from launch.

## Camera pipeline

The [reader](../iOS/App/PortraitMovie.swift) decodes a single burst. It keeps the original 464 × 192 launch patches and up to 64 extra rows below them on frames −6 through −2 relative to nominal impact. Only those five luma images, the setup location and projected ball scale reach the [club detector](../iOS/App/PortraitClubHead.swift). The clock and contact search remain upstream. The model sees neither later frames nor fitted ball trajectories, club selections or launch-monitor readings.

The phone downsamples a 320 × 176 crop by two. A temporal convolutional network sees grayscale values and changes from the burst average. It produces five 80 × 44 heatmaps. Local weighted centers are checked for peak strength, image support, motion, proximity to address and a smooth approach. Padded rows cannot support a prediction. The model either supplies all five positions or defers to the earlier motion search. A small quadratic fit residual alone cannot prove that the club was tracked.

Regulation results use a new v5 sidecar. Optional detector absence or failure preserves the original ball path and fallback. V3 and v4 replay can add the model overlay in memory without editing the earlier shot. No new club-only delivery numbers are used for scoring. See [delivery estimates](PORTRAIT-CLUB-DELIVERY.md), [spin and flight isolation](PORTRAIT-ATTRIBUTION.md) and [the next field study](PORTRAIT-FIELD.md).

## Real phone video

The single archived session had 18 attempts and 17 matched clips. Visual review marked 85 head midpoints independently of the predictions, including 22 with moderate confidence due to blur, overlap or shadows. The original crop partially or fully clipped 14 observations in four swings. Their heads were visible in the expanded image. Both input paths matched byte for byte on the overlapping image rows.

A track meets the study tolerance only if **every one of the five centers is less than six working pixels from its visual label**. This is a localization criterion. The launch monitor did not supply 2D coordinates. Missing traces count as failures. Mean radial errors use returned points only.

| Method | Returned / 17 | All five within tolerance / 17 | Mean error | False approaches / 14 controls |
|---|---:|---:|---:|---:|
| Motion search | 12 | 10 | 2.99 px | 0 |
| Synthetic-only detector | 7 | 4 | 3.54 px | 0 |
| Adapted detector, clip held out | 13 | 13 | 1.82 px | 0 |
| Adapted first, motion fallback | 16 | 16 | 1.95 px | 0 |

On the nine clips with both a neural and a motion reading, mean error was 1.85 and 3.16 px respectively. The synthetic-only model returned five tracks on the shorter crop versus seven with the extra rows. The change in image support alone did not close the gap.

After seeing the synthetic-only results, we adapted the checkpoint in four folds. Whole ordered swing IDs were interleaved across folds. Each phone prediction above came from an adaptation excluding the corresponding swing. Each fold used 65 optimization steps mixing real examples with training renders. No controls were used in fitting. A final model trained on all 17 swings processed the controls and new synthetic panel. The folds share a venue and session. Neither the final weights nor the chosen method have been validated on a new physical session or the new Low camera view. Repeated inspection can bias this comparison.

## Fresh synthetic check

The first run trained on 4,400 synthetic strikes and 440 whiffs and chose epoch 17 of 23 on 520 development strikes and 52 whiffs. The generator creates separate depth-tested head masks including occlusion, exposure and scan timing. No alpha plane enters the network. The synthetic-only detector was compared on station test indices 4000–4239. After phone adaptation, the table below evaluates the final model on **fresh** indices 6000–6239. Four views share the same 240 strikes, with 24 additional practice swings each. Known setup and nominal impact windows make this easier than automatic capture.

| Camera | Motion within tolerance | Final model within tolerance | With fallback within tolerance | With fallback returned |
|---|---:|---:|---:|---:|
| Inward Low | 34 | 228 | 228 | 236 |
| Inward Level | 54 | 237 | 237 | 240 |
| Original | 90 | 217 | 224 | 229 |
| Varied | 67 | 188 | 190 | 201 |

A clipped or invisible reference observation prevents a five-point pass. The combined tracker returned 81 traces across 96 whiff views. A passing club is expected in a whiff. Only an independent ball reading can trigger a regulation score. No post-shot launch predictor was trained or benchmarked in this comparison.

The [aggregate results](../examples/validation/portrait-clubhead.json) include paired gains and losses and counts for each method.

## Reproduction

Use Python 3.13 with the [vision dependencies](../requirements-vision.txt), PyTorch, Node, Xcode and a working OpenGL context. Run from the repository root. Install coremltools 9 in a compatible environment for export. Use CPU instead of MPS on unsupported hardware. This study used an Apple M4, seed 2741, a batch size of 48 and an AdamW learning rate of 0.003 with cosine decay. Hardware-dependent training can vary. The published code uses new output folders and refuses to overwrite prediction logs.

```sh
D=private/club-study
python -m vision.portrait_club_data "$D/extended" train 4400
python -m vision.portrait_club_data "$D/extended" dev 520
python -m vision.portrait_club "$D/extended" "$D/cnn" --device mps
python -m vision.portrait_club "$D/extended" "$D/cnn" --export-only
python -m vision.portrait_club_data "$D/extended" test 240 --paired
for split in train dev test; do
  python -m vision.portrait_club_replay "$D/replay" "$D/cnn/PortraitClub.bin" \
    "$D/extended/$split/inputs" "$D/$split.jsonl"
done
python -m vision.portrait_club_score "$D/test.jsonl" "$D/extended/test/answers" --fit "$D/cnn/fit.json"
```

For independent phone data, supply a private folder of matched ID.json and ID.gray files. Each gray file contains five consecutive 256 × 464 upright uint8 planes at the unchanged launch origin. Supply the actual visible row count via the camera offset. Metadata uses the same geometry fields as the synthetic inputs. Keep a separate CSV with id, k (0–4), x, y, extended_visible (1), one visible point per frame for all five frames. List control IDs separately, one per line. Use disjoint clips and check source identity before assigning folds. Retain missed attempts outside the clip table.

```sh
python -m vision.portrait_club_adapt "$D/cnn" "$D/extended/train" "$D/phone" \
  "$D/labels.csv" "$D/replay" "$D/adapted" --device mps
python -m vision.portrait_club_score "$D/adapted/crossfit.jsonl" "$D/labels.csv" --controls "$D/controls.txt"
python -m vision.portrait_club_data "$D/fresh" test 240 --paired --start 6000
python -m vision.portrait_club_replay "$D/replay" "$D/adapted/final/PortraitClub.bin" \
  "$D/fresh/test/inputs" "$D/fresh.jsonl"
python -m vision.portrait_club_score "$D/fresh.jsonl" "$D/fresh/test/answers" --fit "$D/adapted/final/fit.json"
```

Add only the chosen PortraitClub.bin alongside the optional portrait assets in PORTRAIT_MODEL_DIR. Never commit private video, labels, calibrated models or signed bundles. The synthetic checkpoint SHA-256 was `83d1e01a9d881209d09190f47798ab34b2aece282243acca09cacf9ec4afa25f`. The adapted Core ML export SHA-256 was `764b760f200da0ae6e9402d8183366c2872537515a7b9f2c0cdcca7dde202d2e`.
