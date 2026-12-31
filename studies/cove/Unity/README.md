# Cypress Cove Unity capture

This sequence uses Dimple’s rolling practice range in the [Unity 6000.3.12f1 WebGL player, version 6](https://github.com/ichen27/physics-informed-ml-golf-sim/releases/tag/arc-replay-v6). The [explorer](../../../Unity/Assets/ArcReplay.cs) renders the environment and hides the game ball and tracer. The exported poses let a comparison apply the same ball and tracer to both views. These images do not measure iPhone graphics or frame rate.

## Reproduce the views

Use Rust and a local Google Chrome installation with WebGL 2 on macOS or Linux. Download `arc-replay-v6.zip` from the release above. The Rust tool accepts the original ZIP directly or the extracted folder with `SHA256SUMS.txt` and `Build`. It verifies the release manifest and all listed files before serving the four player payloads on a temporary loopback address. Chrome runs with an isolated temporary profile and a private pipe. No debugging port is opened. Set `COVE_CHROME` to an alternate Chrome executable if needed.

From the repository root, choose a fresh output directory outside the checkout.

```sh
cargo test --locked --manifest-path rust/course/Cargo.toml --lib cove::camera::
cargo test --locked --manifest-path rust/course/Cargo.toml --bin cove-web
cargo run --locked --manifest-path rust/course/Cargo.toml --bin cove-web -- verify ../arc-replay-v6.zip
cargo run --locked --manifest-path rust/course/Cargo.toml --bin cove-web -- ../arc-replay-v6.zip ../cove-views
```

Append `--stills` for the four inspection views only. Append `--headless` for an offscreen Chrome session. For the two camera tracks alone, run `cargo run --locked --manifest-path rust/course/Cargo.toml --bin cove-web -- tracks ../cove-views`. The capture tool checks the returned camera pitch within 0.002° and the image size at 1280 × 720 before saving a JPEG. A failed run leaves the requested output directory unused.

## Match the shot

- `frames.json` pairs each frame with an eye, aim and ball centre in yards, with X right, Y up and Z downrange. The field of view is vertical in degrees. The camera starts at the standard tee pose and tracks the ball from a custom offset.
- `0000.jpg` through `0263.jpg` span 11 seconds at 24 fps. The stock 158 mph driver starts at frame 36. Its [sampled flight](driver.json) takes 5.398 simulated seconds and plays over 6 seconds here. First contact occurs at 235.51 yards in frame 180. A straight illustrative bounce and roll extending the preset with [fairway coefficients](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/10fc881/Unity/Assets/GolfFlight.cs) stops at 247.44 yards in frame 240. This is a synthetic graphics study.
- `stills.json` lists the cameras for `tee.jpg`, `bunker.jpg`, `green.jpg` and `water.jpg` in that order. Camera samples repeat across runs. Wind and water animation use the browser clock and can differ.

The [study input](driver.json) preserves the full-power Driver entry in [Cove.json](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/10fc881/Unity/Assets/Resources/Cove.json) and its 2,650 rpm spin from [Pebble.json](https://github.com/ichen27/physics-informed-ml-golf-sim/blob/10fc881/Unity/Assets/Resources/Pebble.json) at revision `10fc881`. Later changes to the gameplay solver produce a different carry. The camera tests compare all 264 generated poses against the [published track](../media/frames.json).
