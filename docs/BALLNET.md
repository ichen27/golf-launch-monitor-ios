# BallNet shot training v0.1.0

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

See [training coverage](TRAINING-COVERAGE.md) for current split requirements. Published results and archives use their original generators.

The [GitHub release](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/tag/ballnet-shots-v0.1.0) preserves the detector, the exact input tensors for the seven-epoch shot training run and an independent evaluation set. It uses [source revision 85149b0](https://github.com/ichen27/physics-informed-ml-golf-sim/tree/85149b054b5b5273542ed1d0c4c021d59952a322). No model download is required to inspect the [shot breakdown](SHOTS.md) or [interactive report](../examples/shots/trials.html).

## Choose a download

| Release asset | Contents and use |
| --- | --- |
| [BallNet.bin](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/ballnet-shots-v0.1.0/BallNet.bin) | Core ML detector. Copy into `iOS/Fixtures/` before building the app. |
| [shots.pt](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/ballnet-shots-v0.1.0/shots.pt) | Final PyTorch weights for inference, evaluation or further training. |
| [foam.pt](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/ballnet-shots-v0.1.0/foam.pt) | Starting detector for this run. Includes foam and regulation images from the preceding phase. |
| [color.pt](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/ballnet-shots-v0.1.0/color.pt) | Intermediate detector before the [foam adaptation step](COLOR.md#reproduce). |
| [training.zip](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/ballnet-shots-v0.1.0/training.zip) | 405 MB. 34 NumPy batches with all 239,909 labeled RGB patches from 4,342 synthetic clips. |
| [results.zip](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/ballnet-shots-v0.1.0/results.zip) | Training logs, paired benchmark JSON, color regression scores, trial metadata and offline HTML. The printed loss is the last batch of each epoch. |
| [holdout-1.zip](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/ballnet-shots-v0.1.0/holdout-1.zip) and [holdout-2.zip](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/download/ballnet-shots-v0.1.0/holdout-2.zip) | Optional 2.1 GB combined. Extract both into the same directory to score all 979 pre-cut synthetic clips. Keep these separate from training. |
| [SHA256SUMS](../examples/shots/ballnet-shots-v0.1.0/SHA256SUMS) and [HOLDOUT-SHA256SUMS](../examples/shots/ballnet-shots-v0.1.0/HOLDOUT-SHA256SUMS) | Matching manifests are also included with the release. |

## Verify the released training data

Follow the [Rust vision setup](../rust/vision/README.md). Use an authenticated GitHub CLI with repository access, unzip and shasum. Run from the repository root in a fresh output directory. The release check needs neither a renderer nor personal launch data.

```sh
tag=ballnet-shots-v0.1.0
root=private/ballnet
mkdir -p "$root"
gh release download "$tag" --repo ichen27/physics-informed-ml-golf-sim --dir "$root" \
  -p '*.pt' -p BallNet.bin -p training.zip -p results.zip -p SHA256SUMS
(cd "$root" && shasum -a 256 -c SHA256SUMS && unzip -q training.zip && unzip -q results.zip)
cargo run --release --locked --manifest-path rust/vision/Cargo.toml --bin camera-report -- \
  ballnet-check "$root/data/crops"
```

The [release reader](../rust/vision/src/ball/training/archive/release.rs) verifies the 34 shards in order, including all clip identifiers, patch shapes, finite labels and foreground counts. It expects 4,342 training clips. The later [shot schedule](SHOTS.md#reproduce) adds 928 curriculum clips to each split. Use separate folders for the two experiments.

For an offline refit, call `dimple_vision::ball::training::archive::release::reproduce_archived(crops, prior, out, device)` with `data/crops`, the released `foam.pt`, a fresh output path and a LibTorch device. It checks the starting detector against the published digest. The [original procedure](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/176896f90815bb9222203a8adfaeb4d6b4e931ce/docs/BALLNET.md) used MPS, seed 191, seven epochs, AdamW with batches of 192 and cosine decay from 0.00035 toward 0.00018. Hardware and library versions can affect the result. Use the supplied `shots.pt` for the original weights.

The archive stores 32 × 32 RGB byte images in `x`, four float targets per image in `y`, clip identifiers in `seeds` and per-clip positive counts in `positive`. The first target is presence. For a positive patch, multiply the next two values by four to recover center offsets in pixels and compute diameter as 11 + 6 times the last value. There are 96,032 positives and 143,877 negatives. The [rendering recipe](SHOTS.md#reproduce) explains how to regenerate the study with the later expanded schedule. The release includes the actual network inputs in their training order instead of duplicating the 8.6 GiB of rendered training frames.

## Repeat the held-out evaluation

Use the same shell and directory. This reads the archived model. Substitute `retrained.pt` to score a new run. Compare the totals with `matrix/final.json` from the results archive.

```sh
gh release download "$tag" --repo ichen27/physics-informed-ml-golf-sim --dir "$root" \
  -p 'holdout-*.zip' -p HOLDOUT-SHA256SUMS
(cd "$root" && shasum -a 256 -c HOLDOUT-SHA256SUMS && unzip -q holdout-1.zip && unzip -q holdout-2.zip)
cargo run --release --locked --manifest-path rust/vision/Cargo.toml --bin camera-report -- \
  ballnet-score "$root/data/test" "$root/shots.pt" "$root/check.json"
```

The reference detector tracked 867 of 946 strikes. Of 719 regulation strikes, 544 met launch thresholds. No moving track was linked on 33 whiffs. These results measure pre-cut synthetic video. Real phone performance and carry remain unverified.

Only the ball detector and synthetic training artifacts are distributed here. Earlier placement training used a mixed-data checkpoint. The release excludes original personal data, the historical launch calibration, separate spin and foam conversion models and optimizer state. For a fresh study with the extended curriculum, [the Rust packaging function](../rust/vision/src/ball/training/archive.rs) accepts the study data directory and a new output ZIP. Keep the original release files unchanged.
