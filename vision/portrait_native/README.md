# Replay portrait bursts on macOS

This command runs the iOS portrait Core ML models and Swift solver on a folder of calibrated trail-arm bursts. It reads no answer key. The build compiles the app's actual [asset loader](../../iOS/App/Analysis.swift), [detector](../../iOS/App/PortraitDetector.swift) and [solver](../../iOS/App/PortraitSolver.swift). Use macOS with Xcode, Rust and Cargo.

## Build and run

From the repository root, point `INPUTS` at a split of JSON metadata and grayscale JPEG pairs produced by `vision.dual_data`. Each JPEG stacks 16 frames vertically for a total of 464 × 3072 pixels. Point `MODELS` at a private export directory containing `PortraitSetup.bin`, `PortraitDense.bin`, `PortraitPrecision.bin` and `PortraitSolver.bin`. For v3 add `PortraitZone.bin` from the same training run. A six-file app bundle without that model retains fixed-station estimation. Follow the [detector](../../docs/PortraitDetector.md) and [solver](../../docs/PortraitSolver.md) instructions to produce a matching set. Keep the frozen model hashes with the evaluation.

```sh
INPUTS=private/trail-arm/portrait/inputs/dev
MODELS=private/trail-arm/app
OUTPUT=private/trail-arm/native-dev.jsonl
bash vision/portrait_native/build.sh
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib portrait::native::
```

The deprecated standalone launcher remains disabled. For the historical run, use the [Rust adapter](../../rust/lead/src/portrait/native.rs) with `lead::portrait::native::run(inputs, models, destination, binary)`. Each argument is a path. The build command produces `private/native/portrait-burst` by default. Pass a different path to `build.sh` to select a frozen runner. The runner stages a temporary copy beside the output and links its `Portrait/` resources to the given model directory. Use a fresh output file on a local filesystem. The complete result is linked into place only after the Swift process exits successfully.

## Interpretation

The runner passes calibration and decoded luminance pixels to one persistent Swift process. Setup uses the first frame to refine the nearby ball mark. If setup declines the mark, the solver keeps the original coordinates. Each input produces one JSON line in sorted filename order.

| Field | Meaning |
| --- | --- |
| `id` | Input filename stem |
| `setupAccepted` | Whether setup supplied a refined center |
| `values` | [Twelve launch, delivery and spin values](../../docs/PortraitSolver.md), or null for a no-read |
| `track` | Rows of frame index, x, y, diameter and confidence, empty for a no-read |
| `seconds` | Mac inference time for setup, candidate detection and solving, excluding JPEG decoding and transport |

Keep every result, including no-reads and whiffs, when scoring. Use development inputs for iteration and freeze the model set before held-out evaluation. This replay starts with an already localized impact burst. It excludes camera capture, movie timing, automatic triggering, optical spin and the subsequent flight projection.
