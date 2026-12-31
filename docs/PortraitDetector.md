# Portrait ball detection

> **Deprecated for model use.** The historical environments, model exports and commands below are archived. Use the [current model sources and build instructions](ENVIRONMENTS.md).

Dimple’s trail-arm camera looks downrange from beside the golfer’s hands. The [camera setup](DUAL-BALL.md) defines its position and the synthetic renderer. Three portrait-only networks operate on the grayscale area around the ball. Keep the existing detector and refiner for other camera placements.

| Network | Training examples | Native model | Output |
| --- | ---: | --- | --- |
| BallNet, trained from scratch for 10 epochs | 22,000 stationary patches | `PortraitSetup.bin` | Confidence, center and diameter near a setup mark |
| DenseBall, fine-tuned for 2 epochs | 38,500 paired patches | `PortraitDense.bin` | Candidate locations on a 58 × 24 grid |
| PrecisionNet, fine-tuned for 2 epochs | 27,500 paired patches | `PortraitPrecision.bin` | Center, diameter and three uncertainty scales |

Each training schedule covers the same 5,000 strikes and 500 whiffs. The whiffs are stationary controls generated for every tenth training family. A whiff retains the ball. [Setup training](../vision/portrait_detector.py) uses two jittered positive patches per first frame and two negatives that exclude the entire disk. One negative is nearby and one targets a bright contrast peak. This teaches the network to reject off-target marks even when the image contains a ball elsewhere.

[PortraitDetector.swift](../iOS/App/PortraitDetector.swift) accepts 16 upright 464 × 192 grayscale frames. Both burst networks pair each frame with the first one. The dense input averages 2 × 2 pixels, and refinement uses full-resolution 32 × 32 patches centered on half pixels. Coordinates and diameter are in crop pixels. A candidate row contains `[x, y, diameter, probability, scaleX, scaleY, scaleDiameter]`. Setup uses one such crop near the initial mark and returns `[x, y, diameter, probability]` or no reading. Confidence below 0.65, an offset exceeding 8 pixels on either axis, or a diameter outside the open interval (3, 24) rejects a setup reading.

## Reproduce

Use the [vision dependencies](../requirements-vision.txt), Node 24 and OpenGL 3.3. Start in the repository root with fresh private directories. Supply authorized DenseBall and PrecisionNet checkpoints at `WEIGHTS`. These results use the bag-v2 starting pair recorded in the [baseline manifest](../examples/coverage/bag-v3/dev-baseline.json). The [public demo pair](TRAJECTORY.md#try-one-shot-without-any-training-data) can exercise the pipeline with different starting weights.

```sh
P=private/pilot
D=private/trail-arm
WEIGHTS=private/trajectory-demo
mkdir -p private
node course/engine/spin-pilot.js "$P"
python -m vision.dual_data "$P" "$D" portrait
python -m vision.dual_ball "$P" "$D" portrait "$WEIGHTS" --count 5000 --device mps
python -m vision.portrait_detector "$P" "$D/portrait" "$D/portrait/models/setup" --device mps
python -m unittest discover -s tests -p 'test_portrait_detector.py'
```

For CPU training, substitute `--device cpu`. Both training reports record the ordered schedule digest and model hashes. [Export](../vision/portrait_detector_export.py) verifies the checkpoints and matching portrait schedules before conversion. Run on macOS with Core ML available.

```sh
python -m pip install 'coremltools==9.0' 'protobuf==5.29.5'
python -m vision.portrait_detector_export "$D/portrait/models" "$D/app"
```

The exporter compares each native model with PyTorch. Bundle the three resulting files in the app’s `Portrait/` resource directory with the matching solver. Keep model files, labels and recordings private.

## Synthetic development checks

Across 550 first frames, BallNet accepted 547 marks and rejected three. On accepted marks the mean center error fell from 1.025 to 0.353 pixels. The 95th percentile refined error was 1.205 pixels and diameter mean absolute error was 0.204 pixels. Moving each initial mark 48 pixels left produced 3 false accepts. The renderer starts the mark near the actual center with Gaussian noise of 0.85 pixels per axis. This is a close-mark refinement test. A person tapping a wide phone preview may miss by considerably more.

A native macOS replay of the first 24 development windows in sorted input order matched Python candidate counts in all 384 frames. The maximum absolute difference across the 561 candidate rows was below 0.000005, and setup outputs agreed within 0.000002. Both implementations used the same decoded luminance bytes. This checks inference and coordinate conventions. It does not measure camera capture, triggering or iPhone performance.

## Transfer to the general RGB benchmark

The separate [launch-v1 development benchmark](LAUNCH-BENCHMARK.md) passes the original RGB bursts through the same Python tracker and regulation solver for both checkpoint pairs. A pass requires speed within 3 mph and both angles within 1.5°. The table shows passes with no-reads in parentheses. False launches are counted on all 40 whiffs.

| Detector and refiner | Core, 240 | Stress, 60 | Foam, 60 | False launches, 40 |
| --- | ---: | ---: | ---: | ---: |
| Starting bag-v2 | 222 (2) | 54 (0) | 8 (0) | 0 |
| Portrait, 5,500 windows | 199 (16) | 43 (8) | 12 (1) | 0 |

Core gained 3 passes and lost 26, a change of −9.58 percentage points with a paired 95% interval from −13.75 to −5.83. This regression limits the new checkpoints to the portrait pipeline. Foam results use regulation physics. The full launch-v1 test split remained reserved for this comparison. Fresh matched phone recordings are needed to evaluate real setup and flight accuracy.
