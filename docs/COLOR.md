# Ball color and lighting

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

See [training coverage](TRAINING-COVERAGE.md) for current split requirements. Published results and archives use their original generators.

SwingScope looks for white highlights and local color contrast. No color selection is required. On Mac choose **Range → Outdoor iron → Orange foam** or **Yellow foam** and then **Play example swing**. These clips share the same synthetic 9 g EVA iron delivery and alignment with the white foam replay. Orange uses warm light and yellow uses cool light. Both are 1080p clips at 240 fps.

## How well did it track?

On 288 fresh simulated foam strikes, the original detector tracked 20, changing the filter alone tracked 56, and the new filter and retrained weights tracked **267**. A track requires at least five visible post-impact centers within three pixels of their simulated positions at 960 × 540. All strikes count, including misses by the detector. This measures tracking in pre-cut clips. It does not establish iPhone triggering, spin, projected regulation carry or accuracy on a physical product.

![Resting crops from each combination and tracking counts across all 288 foam shots](../examples/color/foam.png)

[Paired results for every trial](../examples/color/trials.json) use the same frames, proposal budget, Python trajectory association and scoring rule in each column. The original and filter-only columns share the original placement weights. The two proposal masks approximate the respective native filters. Interpolation, pixel rounding, decoding and the Swift tracker can differ on a phone.

| Synthetic set | Strikes | Original | Filter only | Retrained |
| --- | ---: | ---: | ---: | ---: |
| Fresh smooth and marked foam | 288 | 20 | 56 | 267 |
| Smooth foam used during development | 216 | 14 | 49 | 199 |
| Varied regulation shots used during development | 360 | 27 | 69 | 333 |
| Earlier white-ball reference at 90 cm and 45° | 126 | 126 | 126 | 126 |

The earlier white-ball set localized 1,523 of 1,553 visible flight frames after retraining, down from 1,542. All 126 still passed the launch limits. On the varied regulation set, 334 shots returned a launch and 312 of 360 were within 3 mph and 1.5° on both angles. The tracker returned no launch on 86 simulated practice swings across both regulation sets. These are separate measures. The launch fit can use frames below the visibility cutoff for scoring. No regulation launch fit was applied to the foam evaluation clips.

## Training and limits

The [placement checkpoint](PLACEMENT.md) used 432 clips. The first update combined those 44,552 crops with 104,514 crops from 2,160 new scenes. It tracked 171 of 216 smooth foam shots. In the app the yellow example missed the resting ball and the dotted foam example lost optical spin. The second update added 864 distinct foam deliveries and reused one fifth of the first color scenes plus the original white set. It used 108,456 crops, including repeated examples. In total **3,456 distinct training clips** contributed across both stages. The six-color sets use synthetic launches. No real phone video was used.

Each split crosses white, yellow, orange, pink, red and lime with daylight, warm, cool, dim, bright and shadowed lighting, both indoors and outdoors. Rendering varies mat tint, ball pigment, exposure, grain, compression, camera pose, launch, club and rolling readout. One spare ball has the same paint. A separate seed range supplies each set. The final 288 foam deliveries were reserved for confirmation after deciding to train on foam. They use a smooth or dotted 9 g, 42.6 mm foam model. Different sets share a renderer and assumptions. We have no evidence yet for how well this transfers to other materials, real backgrounds, glare or very low contrast.

BallNet receives the original RGB crops. The detector keeps compact white regions and adds pixels where a channel is at least 82 and exceeds its 29 × 29 neighborhood mean by at least 34 on an 8-bit scale. At most 24 regions reach the classifier. The native app samples stable RGB at the verified ball. A change of at least 35 in any channel for three frames starts clip processing. A shadow or passing club can trigger analysis. A usable outgoing track is still required to advance play. Recheck the marker when using similar-colored balls or a different mat.

## Reproduce

Use the [Rust vision dependencies](../rust/vision/README.md), the [placement training and confirmation folders](PLACEMENT.md) and the full coverage panels. Reserve at least 10 GB beyond the placement data. The [original comparison](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/176896f90815bb9222203a8adfaeb4d6b4e931ce/docs/COLOR.md) started from a private mixed-data placement checkpoint on Apple GPU hardware. An all-synthetic baseline or a different device can produce different results.

1. On macOS, call [`lead::spin_evidence::simulation::images::library::colors`](../rust/lead/src/spin_evidence/simulation/images/library.rs) with a fresh data directory and two workers for each of `train`, `test`, `foam`, `practice` and `confirm`.
2. In [`dimple_vision::ball::training::ColorTraining`](../rust/vision/src/ball/training.rs), supply the placement training folder, coverage directory, color training folder and initial detector. Call `reproduce_archived` with a fresh `color.pt` output and two workers for the initial 14 epochs. Repeat for eight epochs starting from `color.pt`, adding the practice folder and saving to `foam.pt`.
3. Use [`dimple_vision::ball::score::Study::color`](../rust/vision/src/ball/score.rs) with the same data directory, coverage panel, three splits `test`, `foam` and `confirm`, and the original confirmation folder. Score the placement weights with the legacy mask enabled and then disabled. Leave it disabled for `foam.pt`. Save each result to its own JSON file.

Run these checks from the repository root. The final command uses the saved score for the adapted model.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib -- disjoint_color_trials_and_held_out_controls
cargo test --locked --manifest-path rust/vision/Cargo.toml --lib -- ball::score::tests::
cargo run --release --locked --manifest-path rust/vision/Cargo.toml --bin camera-report -- \
  color private/colors/data private/colors/score.json private/colors/foam.png
```

Continue with the [shot library](SHOTS.md#reproduce) for the current detector. The filename foam.pt identifies the color-stage ball detector for all colors and both ball types. The independent foam-to-regulation model is unchanged. Private checkpoints and training caches stay outside Git. The two new synthetic clips, camera metadata and previews live under [OrangeFoam](../iOS/Fixtures/OrangeFoam) and [YellowFoam](../iOS/Fixtures/YellowFoam).
