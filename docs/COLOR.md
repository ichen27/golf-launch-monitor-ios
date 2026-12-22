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

Use the [vision dependencies](VISION.md) and [placement training and confirmation folders](PLACEMENT.md). The archived run started from the private mixed-data placement checkpoint. Using an all-synthetic baseline or different hardware can change the numbers. The following commands use Apple GPU training. Omit the device option to use CPU. Use a fresh output directory with at least 10 GB available beyond the placement data.

```sh
root=private/colors
rig=private/rig
python -m vision.color_scenes "$root/data"
python -m vision.color_train "$root/data/train" "$rig/train" "$rig/ball.pt" "$root/color.pt" --device mps --coverage private/panels
python -m vision.color_train "$root/data/train" "$rig/train" "$root/color.pt" "$root/foam.pt" --practice "$root/data/practice" --epochs 8 --device mps --coverage private/panels
python -m vision.color_score "$root/data" "$rig/ball.pt" "$root/baseline.json" --legacy-mask --original "$rig/confirm" --coverage private/panels
python -m vision.color_score "$root/data" "$rig/ball.pt" "$root/filter.json" --original "$rig/confirm" --coverage private/panels
python -m vision.color_score "$root/data" "$root/foam.pt" "$root/score.json" --original "$rig/confirm" --coverage private/panels
python -m vision.color_report "$root/data" "$root/score.json" "$root/foam.png"
python -m unittest discover -s tests -p test_color.py -v
```

Continue with the [shot library](SHOTS.md#reproduce) for the current detector. The filename foam.pt identifies the color-stage ball detector for all colors and both ball types. The independent foam-to-regulation model is unchanged. Private checkpoints and training caches stay outside Git. The two new synthetic clips, camera metadata and previews live under [OrangeFoam](../iOS/Fixtures/OrangeFoam) and [YellowFoam](../iOS/Fixtures/YellowFoam).
