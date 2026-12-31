# Offline whole-swing pose check

This is a local macOS analysis of the displayed video. The extractor receives only the movie. It never loads the camera setup, club, simulated skeleton or launch monitor readings. It does not change Dimple scoring.

## Run on a movie

Use a Mac with Xcode and the macOS SDK. Compile from the repository root. Use a fresh private directory for each run. Keep the footage and per-frame results private.

```sh
umask 077
mkdir -p private
mkdir private/pose
xcrun swiftc -O -parse-as-library vision/WholeSwingPose.swift -o private/pose/whole-pose
private/pose/whole-pose examples/engine-video/capture/inputs/train/6548060fab5f5c61086f/swing.mp4 > private/pose/sample.json
```

The included half-second example is a decoder check and may show only part of a person. Pass the original full-swing MOV or MP4 to run this on a longer clip. Do not use a slowed preview or an edited montage for timing comparisons.

The CLI decodes the first video track, applies its display rotation or reflection to the Vision request and emits JSON on standard output. Both physically portrait pixels and a rotated landscape track are supported. Inputs should have square pixels and a constant encoded frame size. Skewed and scaled display transforms are rejected. An unreadable movie or failed Vision request stops the command with a nonzero exit status.

- `width` and `height` describe the displayed frame. `orientation` reports the transform supplied to Vision. `up` can mean a portrait movie if its stored pixels are already upright.
- `decoded` includes every decoded video sample. `hz` is the target analysis frequency of 60. Each analysis tick uses its nearest available frame by presentation timestamp. A source frame is evaluated at most once. Missing video frames are never interpolated.
- `frames[].frame` is the zero-based decode index. `pts` is the presentation timestamp in seconds and `t` is time relative to the first decoded sample.
- `people` counts the observations returned by Apple Vision body pose revision 1. If zero or more than one are reported, the frame keeps an empty `joints` object. A single observation can be incomplete. Each reported point is `[x, y, confidence]` in normalized coordinates, with (0, 0) at the displayed top-left corner. Convert to zero-based pixel centers with `x * width - 0.5` and `y * height - 0.5`.

## Compare matched synthetic views

Build the [Rust Lead CLI](OMNI-FULL-SCENE.md). Run blind extraction first, then supply the matching answer keys to the scorer. The scorer checks dimensions and sampling schedule. Preserve event-to-movie pairing when copying files. Shape and time checks cannot detect two mislabeled movies rendered with identical timing and framing.

```sh
private/pose/whole-pose private/portrait.mp4 > private/pose/portrait.json
private/pose/whole-pose private/landscape.mp4 > private/pose/landscape.json
lead whole-pose private/portrait-truth.json private/pose/portrait.json > private/pose/portrait-score.json
lead whole-pose private/landscape-truth.json private/pose/landscape.json > private/pose/landscape-score.json
lead whole-pose private/portrait-truth.json private/pose/portrait.json \
  --pair private/landscape-truth.json private/pose/landscape.json > private/pose/paired.json
```

The synthetic answer key must provide `event`, `width`, `height`, `fps`, `impact` and every source frame's `joints`. Each joint is a projected `[x, y]` in displayed pixels. The scorer accepts constant 60, 120 or 240 fps and requires a complete 60 Hz analysis schedule. Pairing requires the same event and impact time. Keep real phone recordings separate because a real projection error requires independent labels.

The study counts the nose and both shoulders, elbows, wrists, hips, knees and ankles. Anatomical left and right are preserved. Neck and root predictions are available in the extractor JSON but do not affect the 13-point results.

- `fullyInFrame` requires all 13 projected centers within the frame. A visible club, the top of the head and the tips of the shoes are separate framing questions.
- `visibleJoints` counts in-frame projected positions, including possible occlusions. `readJoints` requires a point at or above the fixed confidence cutoff of 0.5. Use `--confidence` only for a separately labeled sensitivity study. `lowConfidence` counts returned in-frame-target predictions below the cutoff.
- `noPose`, `multiple`, `noReads` and `fullReads` count frames with zero detected people, multiple people, zero usable joint predictions and all 13 usable predictions respectively. Report the total number of sampled frames alongside these counts.
- `meanErrorPx` is mean Euclidean pixel distance on reads. It is null if no reads qualify. Pair results count opportunities in both views and give matched mean errors on exactly the same joints and frames where both had a read. Report the single-view truncation and coverage results alongside these errors.

This is a 2D estimator. Vision can infer hidden joints, swap sides or follow a spectator. Its scores are model confidence values. Pose confidence and low reprojection error do not establish physical joint rotations, ground forces, muscle activation, torque, clubface orientation or ball spin.

## Verify

The optional macOS test uses FFmpeg with libx264 and display-rotation support. It exercises a blank video with and without rotation metadata, checks its 60 Hz timestamps and retains all no-reads. Use stable Rust for the tests below.

```sh
WHOLE_POSE_BIN=private/pose/whole-pose cargo test --locked --manifest-path rust/lead/Cargo.toml --lib -- venue::omni_render::whole::pose:: --include-ignored
```
