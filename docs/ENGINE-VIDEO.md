# Testing Dimple on shared engine shots

The input to Dimple is a video, a player-selected club and a calibrated setup. The ball and club move in the existing [3D impact scene](../vision/optics.frag). The ball follows the shared engine's forward and right positions and its clearance over graded terrain. The renderer adds back the forward and cross slope components to recover height above the level tee plane before interpolation at shutter sample times. The club uses the engine's delivered speed, loft, path, face, attack and impact offsets with Dimple's local swing arc. Spin rotates the surface. This covers the recording around impact. It does not reproduce the golfer's full body motion.

Try the included [driver shot](../examples/engine-video/capture/inputs/train/6548060fab5f5c61086f/swing.mp4) and [whiff](../examples/engine-video/capture/inputs/train/d94b847d2dd281d6bd65/swing.mp4) in a player with frame stepping. Each is half a second at 240 fps. Both use an illustrative synthetic camera. [One event](../examples/engine-video/event.jsonl) and [the evaluator's answers](../examples/engine-video/capture/answers/train.jsonl) accompany the videos. No phone recording is needed for this example.

For short side-by-side camera checks, see the [Omniverse impact pilot](OMNIVERSE.md).

## Render

The historical renderer is available through the [Rust engine-video library](../rust/lead/src/spin_evidence/dual/engine.rs). The renderer uses macOS CGL, FFmpeg with libx264 and ffprobe. Choose a fresh output directory each time. The archived sample files below preserve the original OpenCV run. Rust draws a seeded multiply-with-carry stream for sensor grain. Exact pixel and compressed byte identity can depend on the graphics driver and encoder.

```sh
cargo test --locked --manifest-path rust/lead/Cargo.toml --lib spin_evidence::dual::engine
```

Call `dual::engine::generate` with the event file, output directory, a camera pool and a `Recipe`. Use `[synthetic_profile()]` as the pool for the included fixture. To use a real Dimple capture export, pass its directory and reserved sequence numbers to `profiles`. It needs `phone-shots/*.json` and the corresponding `clips/SEQUENCE.mov` files. Keep this export and all output derived from it private.

```sh
mkdir -p private
node course/engine/generate.js 13 > private/engine-events.jsonl
```

The argument to generate.js is the number of events **per split**. Thirteen covers one pass through the bag. Increase the count to vary each club's shot shapes, delivery and environment. Use a common event file for the whole experiment. An optional family field groups related shots under a shared ID. Duplicate IDs, repeated families or identical delivery and launch combinations across splits fail validation. Keep alternate views of a shot together. Different versions of a run may share events and seeds and must never be combined as independent data.

- The renderer assigns selected recordings round-robin to participating splits in train, dev, test order. Each split needs its own source. Without a phone directory the fixture camera is shared.
- Set `views` to 6 for six treatments of each strike. Lighting cycles through daylight, warm, cool, dim, bright and shade. Scenes vary indoor or outdoor setting, hitting surface, clutter, ball color and mat. These treatments test vision independently of the engine's downrange atmosphere.
- Enable `controls` for a separate whiff per event. These clips have no true impact, delivery or launch label.
- Enable `full` to preserve every source frame timestamp instead of the final 120. Contact has a random sub-frame phase with 56 following frames. This reproduces the observed median from the recording export (54 to 57 in 44 usable launches) and places impact within the [native detector window](../iOS/App/TrajectoryDetector.swift). The club arc stops before it could loop through a second strike. Long preroll is static apart from noise.

## What matches a phone recording

The renderer accepts the landscape rear camera, regulation ball, straight aim, zero radial distortion profile used for the original recordings. It uses the recorded lens height, focal length, roll, pitch, target, tee, ball placement, exposure duration and configured readout. It verifies frame timestamps against the original movie and verifies every output packet against the requested clock. The MP4 stream uses H.264 High, 1920 × 1080, YUV 4:2:0, nominal 240 fps and a 60,000 Hz clock. Original frame intervals, including dropped frames, survive trimming. No B frames are used. MP4 is required by the native replay tool.

**These are synthetic observations.** The rolling shutter setting may be zero because the actual sensor scan is unknown. Recorded ISO scales a noise approximation. The optical blur, tone response, compression, scene geometry, lighting and textures are approximations. No real backgrounds, player footage, original inferred launch or TrackMan labels enter the observations. The setup bypasses camera placement, triggering and alignment mistakes. Real held-out phone shots are still required for field accuracy claims.

## Blind replay and scoring

Use the [private native model setup](IMPACT-VIEWS.md) on a Mac with Xcode. Only give the replay process the relevant inputs directory. Save predictions before opening any answers.

Build the native replay binary with `bash iOS/Tools/build-impact-views.sh`. For each archived split, call [`motion::replay_views`](../rust/lead/src/spin_evidence/contrast/motion.rs) with the input directory, a new predictions directory and the path to the native replay binary. The process receives one clip path at a time. The Rust reader adds projected edge cues when launch and calibration are available. It saves one JSON result per clip.

After freezing all prediction files, score the selected split. For example, to evaluate the two published training examples after replay, store one JSON object per clip in `private/engine-predictions`, named with the clip ID and the `.json` extension.

```sh
cargo run --locked --manifest-path rust/lead/Cargo.toml -- engine-video-score \
  examples/engine-video/capture/answers/train.jsonl private/engine-predictions
```

The [Rust scorer](../rust/lead/src/spin_evidence/dual/engine/score.rs) also accepts in-memory answer rows and predictions keyed by file stem. Each video folder contains swing.mp4 and setup.json. Each evaluator row links the opaque video ID to the engine event ID, camera fingerprint, capture profile, appearance, impact time, delivered club and true launch. Frame entries hold clock ticks, center x/y, projected diameter in full resolution pixels and count of pixels touched by the visible ball during exposure. Coordinates may leave the image. No inference process needs that file.

The scorer rejects missing or extra prediction files. An explicit no-read contributes to the attempt count and cannot pass. The launch gate requires speed within 3 mph and both angles within 1.5°. Errors include sample counts, median and worst absolute differences among returned values. Optical and estimated spin stay separate. Whiffs measure false launches. Tune on development only and reserve the test results for the frozen model.

## Experimental training video

Set `Recipe.training` to true to opt into `engine-video-v2`. Existing examples and the default renderer keep their v1 IDs, timing, appearance and answer format. This creates synthetic video and labels only. It leaves all model weights and live scoring unchanged.

For a small run using the [spin pilot](SPIN-PILOT.md), start with a few training events. Use the illustrative camera or reserve separate training recordings through `profiles`. Set `readout_ms` to `Some(&[0.0, 2.5, 4.17])`, `marking` to `"mixed"` and `controls` to true for the original timing experiment. The downstream archived crop study is a separate step.

```sh
head -n 5 private/spin-pilot-v1/train.jsonl > private/example-train.jsonl
cargo test --manifest-path rust/lead/Cargo.toml --locked --lib spin_evidence::dual::engine
```

- A separate deterministic draw selects each camera, light, scene, ball color, surface, clutter setting and marking from the choices supported by that setting. A small sample can repeat a treatment. With the same event, view and recording pool, separate runs with `marking` set to `"dots"` or `"plain"` hold other factors fixed. Treat these as paired observations of the same shot. The camera allocation check applies within one invocation. Across separate runs, reserve distinct recording lists and compare camera fingerprints before training. Keep all versions of each family in one split.
- The dimpled ball can have a 34-dot pattern or no ink. The shader rotates it from a random starting orientation at the engine's launch rpm and axis during each exposure. Positive tilt bends toward the player's right. The near-impact texture uses a constant rate. Long-flight spin decay, actual ball artwork, club flex and detailed clubface shape are outside this video model. The club mesh uses the delivered center-face angles and offsets. Where supplied, the local contact angles including bulge and roll remain separate evaluator labels.
- Without an override the renderer uses the configured readout, which can be zero when unknown. Each `readout_ms` value is a **simulation hypothesis**. Positive values expose lower rows later. The ±4.17 ms range approximates one 240 fps frame interval. It does not establish the phone's sensor timing. A single value fixes that factor for an entire run. The original setup stays unchanged in blind inputs. Only the answers give `readoutSeconds` and `readoutSource` (`configured` or `simulated`).
- The five existing frame columns stay in place. Centers now use the exposure midpoint of the projected sensor row. The parallel `visibility` list sums per-pixel ball coverage over five shutter samples, divides by the projected disk area and caps at one. This approximates visible area before codec and lens effects. A long blur streak can touch many pixels without providing a usable detection.

The [Rust crop adapter](../rust/vision/src/ball/training/engine.rs) reads only `answers/train.jsonl` and matching training movies, rejects v1 and other splits, verifies timestamps, then decodes a 30-frame contact window at 960 × 540. It uses the color detector's proposal and jitter rules plus up to three visible airborne patches per strike. A stationary ball in a whiff is still a positive for ball detection. No target data enters inference.

For byte-level comparisons with the archived v2 training crops, set `LEAD_SWSCALE_LIB` to the native FFmpeg libswscale 10.1.102 shared library. The ordinary FFmpeg conversion remains available when omitted, and its RGB rounding can change color proposals. With the original converter the Rust adapter reproduced all 350 crops from five archived training clips, including 125 positives and 225 negatives.

Each private NPZ contains `x` (uint8 RGB, N × 32 × 32 × 3) and `y` (float32, N × 4) for [BallNet](../rust/vision/src/ball.rs). Targets give presence, center offsets divided by four and diameter normalized as (d − 11) / 6. Require a completed `summary.json` before consuming the directory. These are supplemental examples for an experimental training recipe. Keep the required [coverage panels](TRAINING-COVERAGE.md) and independent evaluation intact. Synthetic crop counts do not measure real detection accuracy.
