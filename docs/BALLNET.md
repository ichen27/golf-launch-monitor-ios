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

## Reproduce the shot training run

Use a clean checkout at the revision above, Python 3.13, an authenticated GitHub CLI with repository access, unzip and shasum. Run from the repository root using a fresh output directory. This path needs neither a renderer nor personal launch data.

```sh
python3.13 -m venv .venv
source .venv/bin/activate
python -m pip install -r requirements-vision.txt
tag=ballnet-shots-v0.1.0
root=private/ballnet
mkdir -p "$root"
gh release download "$tag" --repo ichen27/physics-informed-ml-golf-sim --dir "$root" \
  -p '*.pt' -p BallNet.bin -p training.zip -p results.zip -p SHA256SUMS
(cd "$root" && shasum -a 256 -c SHA256SUMS && unzip -q training.zip && unzip -q results.zip)
python -m vision.shot_train "$root/data" "$root/foam.pt" "$root/retrained.pt" --reuse --device mps
```

Use `--device cpu` elsewhere. The archived run used MPS, seed 191, 7 epochs, AdamW with batches of 192 and cosine decay from 0.00035 to 0.00018. Hardware and library versions can affect the result. Use the supplied `shots.pt` for the original weights.

The archive stores 32 × 32 RGB byte images in `x`, four float targets per image in `y`, clip identifiers in `seeds` and per-clip positive counts in `positive`. The first target is presence. For a positive patch, multiply the next two values by four to recover center offsets in pixels and compute diameter as 11 + 6 times the last value. There are 96,032 positives and 143,877 negatives. The [rendering recipe](SHOTS.md#reproduce) recreates the intermediate training frames. The release includes the actual network inputs in their training order instead of duplicating the 8.6 GiB of rendered training frames.

## Repeat the held-out evaluation

Use the same shell and directory. This reads the archived model. Substitute `retrained.pt` to score a new run. Compare the totals with `matrix/final.json` from the results archive.

```sh
gh release download "$tag" --repo ichen27/physics-informed-ml-golf-sim --dir "$root" \
  -p 'holdout-*.zip' -p HOLDOUT-SHA256SUMS
(cd "$root" && shasum -a 256 -c HOLDOUT-SHA256SUMS && unzip -q holdout-1.zip && unzip -q holdout-2.zip)
python -m vision.shot_score "$root/data/test" "$root/shots.pt" "$root/check.json"
```

The reference detector tracked 867 of 946 strikes. Of 719 regulation strikes, 544 met launch thresholds. No moving track was linked on 33 whiffs. These results measure pre-cut synthetic video. Real phone performance and carry remain unverified.

Only the ball detector and synthetic training artifacts are distributed here. Earlier placement training used a mixed-data checkpoint. The release excludes original personal data, the historical launch calibration, separate spin and foam conversion models and optimizer state. To package another complete set of shot inputs from a fresh run, use `python -m vision.shot_bundle private/matrix/data private/training.zip` from a checkout containing the [packaging script](../vision/shot_bundle.py).
