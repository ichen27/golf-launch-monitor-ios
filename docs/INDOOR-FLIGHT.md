# Finding the active ball in an indoor bay

This offline study follows the [three-view transfer experiment](THREE-VIEW-TRANSFER.md). It asks whether a harder set of synthetic scenes helps locate the intended ball and whether visible outgoing motion distinguishes a strike from an obstruction. Neither the app nor production weights change.

## Findings

**The harder mixture helped in the original Trail bay. Transfer to other rooms remains poor.** The same new detector and motion rule ran with three different training mixtures. A joint success requires both the correct starting ball and a departure on time. Each entry below compares phone-only, phone plus simple synthetic, and phone plus detailed synthetic.

| Saved development clips | Phone only | Simple mixture | Detailed mixture |
| --- | ---: | ---: | ---: |
| Behind target location | 32/32 | 32/32 | 32/32 |
| Behind on time and correct | 18/18 | 18/18 | 18/18 |
| Behind alarms on controls | 0/14 | 0/14 | 0/14 |
| Standard Trail target location | 0/61 | 1/61 | 23/61 |
| Standard Trail on time and correct | 0/44 | 0/44 | 14/44 |
| Standard Trail alarms on controls | 0/17 | 0/17 | 0/17 |

The detailed mixture had 29 abstentions and 9 wrong locations on Trail. It returned a time within tolerance in 17 of the 44 strikes. Three of those locations were just outside tolerance, so only 14 count as joint successes. Relative to phone-only, this is 14 gains and zero losses on Trail, with no change Behind. The new phone-only system itself improved Behind relative to the previous study. The synthetic examples cannot take credit for that change.

Holding the detailed starting point fixed, the earlier disappearance rule gave 18/18 and 15/44 joint successes. It also fired on 14/14 Behind and 7/17 Trail controls. Requiring visible flight eliminated those 21 alarms at the cost of one joint Trail success. No continuously monitored hours are available. These are conditional counts on saved recordings from one visit per main view. Selected examples were used to design the camera appearance and tracker. Treat both panels as development.

### What happened elsewhere

The additional recordings were separated by source hash and evaluated with the same frozen models. Their exact mount, equipment and processing can differ. Older records were previously used in development. Do not treat these as independent field certification.

| Additional recording | Detailed target location | Detailed joint successes | Control alarms |
| --- | ---: | ---: | ---: |
| Dec 13 indoor landscape, orange ball | 0/42 | 0/27 | 0/15 |
| Dec 13 separate exposure clips | 1/3 | 0/2 | 0/1 |
| Dec 14 home landscape | 14/29 | 1/23 | 0/13 |
| Dec 16 Behind foam, two overlapping pairs | 0/4 | no strikes | 0/4 |
| Overhead proxy, two excerpts from one movie | 2/2 | 0/2 | no controls |
| Intended Lead mount | unavailable | unavailable | unavailable |

The 36 home clips on Dec 14 also include six empty positions and one obscured location. Two false selections occurred on the six empty positions. On those 23 strikes the phone-only and simple mixtures had 0 and 2 joint successes respectively. With the detailed address unchanged, loss alone scored 9/23 and alarmed on 7/13 controls. The confirmation rule can miss real flights on this setup. The additional Dec 14 and late Dec 13 groups are only hours apart. The foam clips are four files showing setup motion, with 49 and 290 frames of overlap in the two pairs.

The original four slower setup frames yielded two correct targets and two correct empty frames for all arms. Eight additional portrait frames from two older videos gave zero hits on four targets for every arm, with 3, 4 and 4 false selections on four empty positions. These are setup checks only.

### Synthetic check

On separate detailed simulated scenes the three arms found 17, 20 and 28 of 30 Behind targets, 3, 13 and 25 of 30 Trail targets and 4, 6 and 26 of 30 Lead targets. On six scenes per view with no active ball the detailed arm selected a distractor 3, 3 and 0 times respectively. These results describe the renderer. They cannot establish real Lead performance.

A subsequent motion check used 15 additional seeded scenes per mount, each with 16 frames sampled at 240 Hz from 25 ms before the illustrative contact. The frozen detailed arm found the right ball and timed 7/12 Behind, 6/12 Trail and 6/12 Lead synthetic departures. The three empty controls per view were quiet. These simplified bursts use one approximate launch motion. They are too short for a fair comparison with the previous longer disappearance window.

The decision rule required at least five percentage points more correct and timely returns on each intended mount without extra alarms or regressions. Behind was already at the ceiling, and measured Lead data is missing. Keep this method experimental. The [next visit checklist](../examples/measurement/indoor/Capture.md) includes a prefilled schedule, empty observation columns and visit records for capture failures and idle exposure.

## How it works

* **Camera.** The procedural scene projects metric ball, club and mat coordinates from three randomized pinhole viewpoints. Both versions share the 42.67 mm ball and camera. The harder one adds an approximate golfer, clubhead overlap, projected range graphics, spot lighting, shadows, surface variation and up to three spare balls. These are compact synthetic training images. The appearance and short motion are approximate, with no calibrated phone optics or launch truth.
* **Selection.** Propose bright regions at several scales and estimate a center from the top and width of each visible cap. Include radial color, contrast, upper-edge and nearby shadow features. Favor the framed region softly when ranking candidates. Search the lower half of full portrait Behind and all of each landscape image without a tap. No impact or launch metadata reaches inference.
* **Training.** Four earlier Behind videos supplied 23 frames with 14 positives and nine negatives. Add 96 simulated families × three views in each mixture, including 16 empty positions per view. Use 50% real and 50% synthetic weight, or 100% real for the control. Within each source, positives carry 25% of candidate weight. Use 96 Extra Trees with maximum depth 12, minimum leaf size two and seeds 41, 73 and 137. Take median scores per candidate across seeds. Apply a raw score cutoff of 0.50 to the highest ranked point. These scores are uncalibrated. There are no pretrained weights.
* **Flight.** Compare four preceding frames to an eight-frame window starting at loss. Require sustained loss of the ball and at least three compact, newly moving observations linked back to the same starting position. Bound frame steps, changes in direction and size. Reject unsupported losses. Reflections remain possible distractors. Very short tracks, dim balls, nonstandard trajectories or smeared flight may fail.
* **Scoring.** On native 1920 × 1080 movies use frame 380 Behind or 60 Trail, zero-based. Downsample by area to 960 × 540, rotating Behind clockwise. The two high-angle proxy windows use their supplied 960 × 540 grayscale grid at frame 0. Mark resting centers from the pixels. Accept locations within three working pixels, equivalent to six original pixels for the high-speed movies. Accept timing within two frames either side of the interval from last rest to first visible departure. A missing estimate fails. No ball speed, spin or 3D motion accuracy is measured.

## Run a private comparison

Run the Rust tests from the repository root. For a private replay, use a fresh directory with the frozen inputs and withheld key. Scoring writes a new `scores.json` and refuses to replace an existing report.

```bash
cargo test --locked --release --manifest-path rust/lead/Cargo.toml --lib venue::indoor::
cargo run --locked --release --manifest-path rust/lead/Cargo.toml -- indoor-score "$ROOT" "$SEALED_KEY"
```

The archived Rust APIs in `lead::venue::indoor` are `bay::generate_archived` for the paired rasters, `study::indoor_archived` for the trees and blind locations, and `departure::replay_archived` for timing with FFmpeg. The optical controls use native Rust rasterization and JSON tree weights. Study results above are from the [frozen historical implementation](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/cec19469e8f970729d14cfdd648ba89f1b41f364). Newly fitted detectors require their own comparison. Set `LEAD_INDOOR_STUDIES` to the private study parent for the archived inventory, projection and report checks.

Use a new private ROOT for each study. In addition to the generated bays directory, prepare these files.

- RUN.md records the [predeclared protocol](../examples/measurement/RUN.md). Put all real sources in phone.jsonl using the [measurement inventory](MEASUREMENT-SPLITS.md), one source per event and camera. Keep frame extraction records with the SHA-256 of each source and derived frame. Audit session, day and family membership before any fit.
- Place upright uint8 RGB arrays in frames/STEM.npy. List them in train-phone.json or blind-phone.json using stem, view and event_id. Training adds arm set to real and center as a working [x, y] or null for empty. Blind data adds only panel. Keep stable names across every stage. Check the source-to-frame mapping independently. A hash check alone cannot detect the wrong crop or an incorrect clock.
- movies.json is a list of sequence, date, view and path for the blind movies. Format stems using the lowercase view and three-digit minimum sequence, such as trail-003. The replay adapter expects raw horizontal 1920 × 1080 movies for Behind and Trail. Its lead branch is for the old gray proxy excerpts only. Real Lead bursts require the [native export and timing protocol](STRIKE.md).
- Seal a separate dictionary indexed by evaluation stem, including the synthetic rows in bays/key.json. Use panel, center, status and bracket. The [earlier reference contract](THREE-VIEW-TRANSFER.md) defines the coordinate conversion, static panels, strike and control labels and unavailable observations. Never put the key in the blind roster. Run the join only after locked.json exists.

The initial comparison verified 828 source rows and froze locations on 257 evaluation frames and timing on 137 movies. A separately locked follow-up replayed 43 additional historical clips with the same fitted trees. The private frames, individual results, fitted models and identifying metadata stay outside Git. Keep personal logs out of version control.
