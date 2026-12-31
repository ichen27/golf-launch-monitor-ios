# How much spin transfers from simulated contact?

This numeric experiment starts with a frozen launch. It compares five sources of spin labels and five regression models. It leaves the iPhone tracker, optical spin path, scoring, saved replays and prior benchmarks in place. The test data are new simulated deliveries. They do not establish phone accuracy.

## Reproduce the study

Use stable Rust, Cargo and Node 24 from the repository root. The [Rust library](../rust/lead/src/spin_evidence/contact.rs) preserves the retired experiment for offline comparisons. The first command runs public fixtures, including eight-shot smoke exports. The second regenerates the archived schedules and checks the linear models against the original development and test results. Both use temporary output directories.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib spin_evidence::contact::
cargo test --locked --release --manifest-path rust/lead/Cargo.toml --lib \
  archived_joint_coverage_and_contact_regression -- --ignored
node --test course/range/contactData.test.js
```

For a full refit use a new directory. Generate the two engine panels with `node course/contact_data.js --out private/contact-v2/data`, then use this Rust library example. Smoke rows overlap the full split. Keep the two runs separate.

```rust
use lead::spin_evidence::contact::{benchmark, sensitivity, write, SPLITS};
use std::path::Path;

fn main() -> Result<(), String> {
    let root = Path::new("private/contact-v2");
    for split in SPLITS {
        write(&root.join("joint"), split, None)?;
    }
    println!("{}", benchmark(root)?);
    println!("{}", sensitivity(root)?);
    Ok(())
}
```

The [full matrix](../examples/contact/benchmark.json) and [input sensitivity scores](../examples/contact/sensitivity.json) contain synthetic aggregates only. The [paired manifest](../examples/arc-lab/paired-contact-v2.json) records generator hashes, runtime, units and strike coverage. Find the [joint manifests](../examples/contact/). Numeric checksums depend on runtime versions. The reader checks each local file against its own manifest and verifies schema, counts and seed ranges.

## Matched deliveries

Each source has 100,000 training, 10,000 development and 10,000 test outcomes. They share inputs within a delivery family. Across both families there are **240,000 distinct seed assignments** and 600,000 outcomes.

| Family | First train / dev / test seed | What changes |
| --- | --- | --- |
| Nine clubs | 92,100,000 / 92,300,000 / 92,500,000 | The [original](JOINT-STRIKES.md) schedule and two ways of sampling both strike coordinates. Delivery speed, attack and path match across the three profiles. |
| Driver and 7 iron | 120,000,000 / 121,000,000 / 122,000,000 | The [free head](../course/range/freeHead.js) and [range control](../course/range/impact.js) see the same seven inputs. Each learns from its own launch and spin. |

Keep siblings together across splits. The two families have different equipment and delivery distributions, so only within-family comparisons isolate the changed factor. The training counts with both absolute lateral offset above 6 mm and absolute vertical offset above 4 mm are 0 for original, 16,784 for centered, 45,980 for challenge and 42,485 for each paired solver.

Each CSV line has seed, club (0 for 7 iron, 1 for driver), club speed, dynamic loft, attack, face, path, side and height. Its final ten fields are ball speed, elevation, direction, spin and axis from the free head followed by the same fields with a `control_` prefix. Speeds use mph, angles use degrees, strike coordinates use mm and spin uses rpm. Positive side points toward the toe and positive height points up. The sampler mixes two face ellipses. It assumes illustrative head inertia, zero initial angular velocity and a single contact response. It omits a reacting shaft, turf and hosel contact.

## What the learner sees

Every architecture gets ball speed, elevation, direction, club speed, attack, path, side and height in that order. Each input receives independent Gaussian noise with standard deviations **1.6 mph, 0.9°, 0.6°, 5 mph, 1.6°, 2.1°, 5 mm and 7 mm**. These are stress assumptions. Noise draws match across models and sibling events. No club, face, dynamic loft, seed or target enters these features.

[The models](../rust/lead/src/spin_evidence/contact/model.rs) combine those eight observations with speed ratio, vertical and lateral delivery components, transverse magnitude and absolute lateral motion and strike offsets. They estimate backspin and signed lateral spin together, then convert to rate and axis. A residual network adds a correction to a fixed plane and impulse approximation. The other four predict components directly.

| Training source | Family ranked first on matched dev | Matched test RPM MAE | Axis MAE | Both thresholds per shot |
| --- | --- | ---: | ---: | ---: |
| Original | Gradient boosting | 568.2 | 4.91° | 194 / 10,000 |
| Centered | Gradient boosting | 566.3 | 4.88° | 216 / 10,000 |
| Challenge | Gradient boosting | 570.5 | 5.08° | 189 / 10,000 |
| Range | Gradient boosting | 305.5 | 5.95° | 268 / 10,000 |
| Free head | Dense network | 387.2 | 7.88° | 227 / 10,000 |

The ranking criterion is development RPM MAE divided by 100 plus wrapped axis MAE in degrees. This retrospective comparison reports every alternative, including ridge regression and extremely randomized trees. Each score contains count, mean absolute error, signed bias and the number of shots strictly below **both** 100 rpm and 1°. A low mean does not guarantee that both targets hold for every shot.

### Where the network loses precision

The [sensitivity experiment](../rust/lead/src/spin_evidence/contact.rs) retrains the same 48/24-unit network after removing selected input errors from both training and testing. Each row has 10,000 free-head test shots.

| Inputs made exact | RPM MAE | Axis MAE |
| --- | ---: | ---: |
| None | 387.2 | 7.88° |
| Launch only | 364.7 | 7.66° |
| Club path only | 374.2 | 5.86° |
| Strike height only | 278.9 | 7.23° |
| All motion and strike coordinates | 120.7 | 2.54° |
| All eight inputs | 31.4 | 0.81° |

The exact-input case reaches the mean targets inside one simulator. Only 7,833 shots meet both individual thresholds. The noisy case shows why a regression benchmark using perfect delivery can overstate what a camera can recover. Errors in real images may be correlated or biased. Real contact can differ from either solver.

## Replay with private camera observations

Call [`contact::export`](../rust/lead/src/spin_evidence/contact/replay.rs) with the panel directory, the frozen dual-pose NPZ, a fresh private output path and an optional historical correction file. Replay reads only the following arrays from a chronological dual-pose archive. Use the same shot order for all arrays. Missing values use NaN. The source may contain labels, which are ignored.

- `launch` has three columns of ball mph, elevation and direction. `base` has four columns of offset, height, prior rpm and prior axis.
- `pose` and `difference` are the two 18-column fits in [pose::PARAMETERS](../rust/lead/src/spin_evidence/contrast/pose.rs) order. The former supplies the lateral offset and vertical swing arc. The latter supplies height, motion, recoil scale and vertical release.
- `flight` uses the four [short-flight residuals](../rust/lead/src/venue/flight_study/residual.rs). The anchored first component contributes one cue. A missing cue contributes zero adjustment.

The output is a fresh NPZ with five launch columns for each of `baseline`, `free` (ridge trained only on free-head data), `cue` (prior rate plus four camera cues, with free-head axis) and `blend` (average of the free and cue rates, same axis). Every phone comparison is retrospective. One recording day informed the choice of ridge for replay, the historical cue subset and the cue signs and scales. The synthetic development winner for free-head data was a dense network. The replay choice answers a different question and needs a fresh phone day. The two simulated clubs leave wedges, long irons and woods outside direct training coverage. The masks `used_pose` and `used_flight` identify coverage. Missing required poses retain the baseline. A missing baseline stays missing.

Passing `Some(Path::new("private/history.npy"))` adds an earlier-date rate correction with the same free-head axis. Each historical row contains half the reciprocal swing radius in metres, lateral and vertical offsets in mm, attack in degrees and a rate residual in rpm. Generate each residual as reference minus the prior prediction from a fit that excludes its entire date. Exclude the camera evaluation day from every stage of this file. The correction normalizes current cues using only observations through the current shot. Reset at a session boundary.

For an [Arc Lab comparison](ARC-LAB.md), score against primary first landings with the same flight calibration for every model. Keep all reference attempts in the coverage ledger. Separate phone-only results from controls that substitute reference spin or all launch fields. Freeze candidates before collecting a new paired session and check timing, large misses and club groups before changing live readings.
